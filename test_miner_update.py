import copy
import io
import json
import hashlib
from pathlib import Path
import tempfile
import unittest
from unittest.mock import patch
import zipfile
import miner_update as update
from contribution import atomic_json
import test_rig as fixture
from testing_support import windows_only


class PackageTests(unittest.TestCase):
    def test_unknown_version_and_tampered_selection_fail_closed(self):
        with self.assertRaises(ValueError):update.descriptor('../../outside')
        with tempfile.TemporaryDirectory() as folder:
            atomic_json(Path(folder)/'miner-install.json',{'version':'99.0.0'})
            with self.assertRaises(ValueError):update.active_executable(folder)

    def test_official_release_requires_exact_asset_url_and_sha256(self):
        def run(value):return update.latest(opener=lambda *a,**k:io.BytesIO(json.dumps(value).encode()))
        for version in update.CATALOG:
            item=update.descriptor(version)
            payload={'tag_name':version,'assets':[{'name':item['asset'],'browser_download_url':item['url'],'digest':'sha256:'+item['archive_sha256']}]}
            with self.subTest(version=version):
                self.assertTrue(run(payload)['installable'])
                for field,value in [('digest','sha256:'+'0'*64),('browser_download_url','https://example.org/miner.zip')]:
                    bad=copy.deepcopy(payload);bad['assets'][0][field]=value
                    self.assertFalse(run(bad)['installable'])
        payload['tag_name']='3.9.0';self.assertFalse(run(payload)['installable'])

    def test_rejects_prereleases(self):
        with self.assertRaises(ValueError):update.latest(opener=lambda *a,**k:io.BytesIO(b'{"tag_name":"3.8.2","prerelease":true}'))

    def package(self):
        binary=b'fixture, never executable';stream=io.BytesIO()
        with zipfile.ZipFile(stream,'w') as z:
            z.writestr('SRBMiner-Multi-3-8-1/SRBMiner-MULTI.exe',binary)
            z.writestr('../../outside.txt','must not extract')
        data=stream.getvalue();entry={'archive_sha256':hashlib.sha256(data).hexdigest(),'exe_sha256':hashlib.sha256(binary).hexdigest()}
        return binary,data,entry

    def test_download_stays_in_memory_and_never_touches_temp(self):
        # O Defender bloqueia a leitura do ZIP do SRBMiner gravado em %TEMP% (WinError 225).
        binary,data,entry=self.package()
        with (tempfile.TemporaryDirectory() as folder,tempfile.TemporaryDirectory() as temp,
              patch.dict(update.CATALOG,{'3.8.1':entry}),patch.object(tempfile,'tempdir',temp),
              patch.object(tempfile,'TemporaryDirectory',side_effect=AssertionError('sem %TEMP%')),
              patch.object(tempfile,'NamedTemporaryFile',side_effect=AssertionError('sem %TEMP%'))):
            target=update._stage('3.8.1',folder,opener=lambda *a,**k:io.BytesIO(data))
            self.assertEqual(target.read_bytes(),binary)
            self.assertEqual(list(Path(temp).iterdir()),[])
            self.assertEqual((Path(folder)/update.descriptor('3.8.1')['asset']).read_bytes(),data)
            self.assertEqual(list(Path(folder).glob('*.download')),[])

    @windows_only("proxy de contribuição")
    def test_stage_extracts_only_verified_binary_and_selection_is_explicit(self):
        binary,data,entry=self.package()
        with tempfile.TemporaryDirectory() as folder,patch.dict(update.CATALOG,{'3.8.1':entry}):
            target=update.stage('3.8.1',folder,opener=lambda *a,**k:io.BytesIO(data))
            self.assertEqual(target.read_bytes(),binary)
            self.assertEqual(update.selected_version(folder),'3.8.0')
            self.assertFalse((Path(folder)/'outside.txt').exists())
            self.assertEqual(len(list(Path(folder).rglob('*.exe'))),1)
            update.select('3.8.1',folder);self.assertEqual(update.selected_version(folder),'3.8.1')

    @windows_only("proxy de contribuição")
    def test_nested_384_layout_extracts_only_the_pinned_member(self):
        binary=b'verified nested fixture';stream=io.BytesIO()
        member=update.CATALOG['3.8.4']['archive_member']
        with zipfile.ZipFile(stream,'w') as z:
            z.writestr(member,binary)
            z.writestr('unexpected/SRBMiner-MULTI.exe',b'not the selected executable')
            z.writestr('../../outside.txt',b'not extracted')
        data=stream.getvalue()
        entry={'archive_member':member,'archive_sha256':hashlib.sha256(data).hexdigest(),'exe_sha256':hashlib.sha256(binary).hexdigest()}
        with tempfile.TemporaryDirectory() as folder,patch.dict(update.CATALOG,{'3.8.4':entry}):
            target=update.stage('3.8.4',folder,opener=lambda *a,**k:io.BytesIO(data))
            self.assertEqual(target.read_bytes(),binary)
            self.assertEqual(len(list(Path(folder).rglob('*.exe'))),1)
            self.assertFalse((Path(folder)/'outside.txt').exists())
            self.assertEqual(update.selected_version(folder),'3.8.0')

    @windows_only("proxy de contribuição")
    def test_nested_package_rejects_a_binary_in_an_unreviewed_location(self):
        binary=b'fixture';stream=io.BytesIO()
        with zipfile.ZipFile(stream,'w') as z:z.writestr('other/SRBMiner-MULTI.exe',binary)
        data=stream.getvalue();entry={**update.CATALOG['3.8.4'],'archive_sha256':hashlib.sha256(data).hexdigest(),'exe_sha256':hashlib.sha256(binary).hexdigest()}
        with tempfile.TemporaryDirectory() as folder,patch.dict(update.CATALOG,{'3.8.4':entry}),self.assertRaises(ValueError):
            update.stage('3.8.4',folder,opener=lambda *a,**k:io.BytesIO(data))

    @windows_only("proxy de contribuição")
    def test_bad_archive_or_binary_never_installs_or_selects(self):
        binary,data,entry=self.package()
        for corrupted in ('archive_sha256','exe_sha256'):
            with self.subTest(corrupted=corrupted),tempfile.TemporaryDirectory() as folder:
                bad={**entry,corrupted:'0'*64}
                with patch.dict(update.CATALOG,{'3.8.1':bad}),self.assertRaises(ValueError):
                    update.stage('3.8.1',folder,opener=lambda *a,**k:io.BytesIO(data))
                self.assertFalse(list(Path(folder).rglob('*.exe')))
                self.assertEqual(update.selected_version(folder),'3.8.0')

    @windows_only("proxy de contribuição")
    def test_verified_local_package_installs_without_network_and_still_checks_exe(self):
        binary,data,entry=self.package()
        with tempfile.TemporaryDirectory() as folder,patch.dict(update.CATALOG,{'3.8.1':entry}):
            archive=Path(folder)/update.descriptor('3.8.1')['asset'];archive.write_bytes(data)
            with patch.object(update.urllib.request,'urlopen') as network:
                target=update.stage('3.8.1',folder,opener=network)
                self.assertEqual(target.read_bytes(),binary);network.assert_not_called()
            target.unlink()
            archive.write_bytes(b'corrupt cached package')
            with self.assertRaises(ValueError):update.stage('3.8.1',folder)
            self.assertFalse(target.exists());self.assertEqual(update.selected_version(folder),'3.8.0')

    def test_old_or_stale_service_cannot_activate(self):
        with tempfile.TemporaryDirectory() as folder:
            with self.assertRaises(RuntimeError):update.request_activation('3.8.1',folder)

    def test_corrupt_background_cache_does_not_prevent_app_start(self):
        with tempfile.TemporaryDirectory() as folder:
            Path(folder,'miner-release-check.json').write_text('{broken')
            checker=update.MinerUpdateChecker(folder);self.assertEqual(checker.next_check,0)

    def test_background_check_respects_persistent_six_hour_interval(self):
        with tempfile.TemporaryDirectory() as folder:
            atomic_json(Path(folder)/'miner-release-check.json',{'checked_at':update.time.time()})
            checker=update.MinerUpdateChecker(folder)
            with patch.object(update,'latest') as fetch:
                self.assertFalse(checker.start());fetch.assert_not_called()


class ActivationOnlyTests(unittest.TestCase):
    def setUp(self):
        self.fixture=fixture.RigManagerTests('test_start_six_independent_miners_controllers_scoped_index_uuid');self.fixture.setUp()
        self.m=self.fixture.manager;self.backend=self.fixture.backend
        self.paths={'3.8.0':self.m.miner_path,'3.8.1':self.fixture.root/'SRBMiner-Multi-3-8-1/SRBMiner-MULTI.exe'}
        self.patches=[patch.object(update,'executable',side_effect=lambda v,*a,**k:self.paths[v]),patch.object(update,'selected_version',return_value='3.8.0'),patch.object(update,'select')]
        self.selection=self.patches[-1].start()
        for item in self.patches[:-1]:item.start()

    def tearDown(self):
        for item in self.patches:item.stop()
        self.fixture.tearDown()

    def test_update_preserves_disabled_boards_wallets_and_settings(self):
        settings=self.m.settings();settings['gpu_settings']={'GPU-test-1':{'enabled':False,'wallet':'prl1'+'q'*40}}
        atomic_json(self.m.settings_path,settings);self.m.reconcile();before=self.m.settings_path.read_bytes()
        self.m.activate_miner('3.8.1');self.m.reconcile()
        self.assertEqual(self.m.settings_path.read_bytes(),before)
        self.assertIsNone(self.m.devices['GPU-test-1']['miner_pid'])
        self.assertEqual(self.m.miner_path,self.paths['3.8.1'])
        snapshots={key:{'miner_running':True,'miner':{'version':'3.8.1','hashrate':80,'hashrate_at':1000}} for key,e in self.m.devices.items() if e['enabled']}
        self.m.validate_miner_update(snapshots)
        self.assertIsNone(self.m.miner_update_pending)
        self.assertEqual(update.read(self.m.state_dir/'miner-update.json')['state'],'installed')

    def test_failed_health_rolls_back_without_changing_settings(self):
        self.m.reconcile();self.m.activate_miner('3.8.1');self.m.reconcile()
        self.m.clock=lambda:1200;self.m.validate_miner_update({})
        self.assertEqual(self.m.miner_path,self.paths['3.8.0'])
        self.assertEqual(update.read(self.m.state_dir/'miner-update.json')['state'],'rolled_back')
        self.m.reconcile();self.assertTrue(all(e['miner_pid'] for e in self.m.devices.values()))

    def test_external_or_unconfirmed_stop_preserves_selection(self):
        self.m.reconcile();self.m.devices['GPU-test-0']['external_readonly']=True
        with self.assertRaises(RuntimeError):self.m.activate_miner('3.8.1')
        self.selection.assert_not_called()
        self.assertEqual(self.backend.stopped,[])

    def test_failed_stop_never_changes_selected_executable(self):
        self.m.reconcile()
        with patch.object(self.m,'stop_gpu',return_value=False),self.assertRaises(RuntimeError):
            self.m.activate_miner('3.8.1')
        self.selection.assert_not_called();self.assertEqual(self.m.miner_path,self.paths['3.8.0'])

    def test_wrong_version_or_stale_hash_does_not_validate_update(self):
        self.m.reconcile();self.m.activate_miner('3.8.1');self.m.reconcile()
        for version,stamp in [('3.8.0',1000),('3.8.1',700)]:
            snapshots={key:{'miner_running':True,'miner':{'version':version,'hashrate':80,'hashrate_at':stamp}} for key in self.m.devices}
            self.m.validate_miner_update(snapshots)
            self.assertIsNotNone(self.m.miner_update_pending)

    def test_pending_validation_survives_service_recreation(self):
        self.m.reconcile();self.m.activate_miner('3.8.1');self.m.publish()
        recreated=self.fixture.make_manager()
        self.assertEqual(recreated.miner_update_pending['previous_version'],'3.8.0')


class CorruptStateTests(unittest.TestCase):
    """Arquivo de estado em branco/meio gravado não pode travar a janela de atualização."""
    def test_read_treats_blank_or_partial_json_as_empty(self):
        with tempfile.TemporaryDirectory() as folder:
            for content in ('','   ','{"devices": {'):
                with self.subTest(content=content):
                    path=Path(folder)/'state.json';path.write_text(content,encoding='utf-8')
                    self.assertEqual(update.read(path),{})

    def test_update_window_closes_after_check_with_corrupt_registry(self):
        import tkinter as tk
        import miner_update_ui as ui
        try:root=tk.Tk()
        except tk.TclError as error:self.skipTest(f'Tk indisponível: {error}')
        root.withdraw()
        try:
            with tempfile.TemporaryDirectory() as folder:
                (Path(folder)/'rig-manager.json').write_text('   ',encoding='utf-8')
                result={'version':'3.8.5','current':'3.8.4','newer':True,'installable':False}
                with patch.object(ui,'STATE_DIR',Path(folder)),patch.object(ui.update,'latest',return_value=result),\
                     patch.object(ui.update,'base_directory',return_value=Path(folder)),\
                     patch.object(ui.messagebox,'showinfo') as blocked:
                    window=ui.show_miner_update(root)
                    buttons={}
                    def collect(widget):
                        for child in widget.winfo_children():
                            if isinstance(child,tk.Button):buttons[child.cget('text')]=child
                            collect(child)
                    def act():
                        collect(window);buttons['Verificar agora'].invoke()
                        root.after(700,finish)
                    def finish():
                        self.assertEqual(str(buttons['Verificar agora'].cget('state')),'normal')
                        window.protocol('WM_DELETE_WINDOW')  # handler registrado
                        window.tk.call(window.protocol('WM_DELETE_WINDOW'))
                        root.quit()
                    root.after(700,act);root.mainloop()
                    blocked.assert_not_called()
                    self.assertFalse(window.winfo_exists())
        finally:root.destroy()

    def test_collector_survives_unreviewed_selected_version_and_cycle_errors(self):
        import monitor
        collector=monitor.Collector()
        with patch.object(collector,'rig_reader') as reader,patch('monitor.miner_process_ids',return_value=set()),\
             patch('miner_update.active_executable',side_effect=ValueError('Versão ainda não revisada')):
            reader.sample.return_value={'schema_version':2,'devices':[],'totals':{},'ignored_devices':[],'error':None}
            sample=collector.sample()
            self.assertFalse(sample['miner_executable_available'])
        calls=[0]
        def flaky():
            calls[0]+=1
            if calls[0]==1:raise RuntimeError('falha transitória')
            collector.stop.set()
            return {'collected_at':1.0,'rig':{'devices':[]}}
        with patch.object(collector,'sample',side_effect=flaky),patch('monitor.exception_once'):
            collector.work()
        self.assertEqual(calls[0],2)
        self.assertFalse(collector.samples.empty())
