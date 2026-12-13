"""Official SRBMiner discovery and verified, side-by-side Windows packages."""
from __future__ import annotations
import argparse
import hashlib
import json
import os
from pathlib import Path
import re
import queue
import threading
import time
import urllib.request
import zipfile
from fsutil import atomic_json

RELEASES_URL='https://github.com/doktor83/SRBMiner-Multi/releases'
API_URL='https://api.github.com/repos/doktor83/SRBMiner-Multi/releases/latest'
DEFAULT_VERSION='3.8.0'
CATALOG={
 '3.8.0':{'archive_sha256':'33eef5f8946259290013ce370a746a85f91c2bbcd81fcefa1aad904dd9a912f8','exe_sha256':'6eb4e0bc37d65fdf7644ab620737e14f4c7dfa9666acde43d5f38ab1e9094ac1'},
 '3.8.1':{'archive_sha256':'16bd455557bd3698e004d1f6b5d19290b9b59e9f9c8ef9245acafdaeb2413e79','exe_sha256':'2f7e60a17fcc65ddd3c7f5821666a6ae11ef6c1f2c95331bb7e46793c032b688'},
 '3.8.3':{'archive_sha256':'92af8d2db5bc96df62825487e7f384b8ab04e5db26a634e29c2cd86dcbb87d0e','exe_sha256':'1a58995232c96501a8c17139db5404527d9ec0b57863ae03605dd477e181ffdf'},
 '3.8.4':{'archive_sha256':'68ec24cbe24e795dd4677e981967563dc7eaea21706289df6b4b0af667789baa','exe_sha256':'5d235cfa8ff75659f5264817a356e689e087eb0f9b94218a80c5a3f25ffd1171',
          'archive_member':'SRBMiner-Multi-3-8-4/Win/SRBMiner-Multi-3-8-4/SRBMiner-MULTI.exe'},
 '3.8.6':{'archive_sha256':'d44aa90bf857e526805c95e153b8c089c2188dae5ba0c4fad83d516168fb424b','exe_sha256':'d072fc7012fe1d56f27253d7e41931afd0e3df349fbcc947f2243151baa6ab29'},
 '3.8.7':{'archive_sha256':'cbfc6fa4daf22641e0f845922f8fbccff7ff1dc144af7316061bca06b76cfb1f','exe_sha256':'dde3740fd6ee9e7fd3832edd98c9fb838df2344ef05b5ecbcd87997dfb5d3348'},
 '3.8.9':{'archive_sha256':'4bee6f04077b59275ff227864d2ebb231543c758480baf928446c011fe87b5f9','exe_sha256':'9d1da3dc8697480d468244bb8e46e2e2a9e432f551454384023c9fdb7267dbb3'},
 '3.9.2':{'archive_sha256':'47ae0f8ad497ed1444b142f9420d45322bf31ff099df97552cd09d61ab3f86ba','exe_sha256':'a0c8f148031ec6116dedebf93b1914b2e7119538610761569396897b9cb9dd8b'},
 '3.9.3':{'archive_sha256':'68096f2175bcf3b81b7d27cd1b4a3a2df73822673476dd3b554ff5f961aece49','exe_sha256':'09bfaf6ed74434aaff4378e325b0617a33330060addb6d04677656374459a7fe'},
 '3.9.4':{'archive_sha256':'5b6e29e7053dd41ce0fd50f6026f0379117b643ef6b17def677bfcedf9feb81b','exe_sha256':'b8153feee64758dcaa3ff980699878b3c360d1ece0ad523f34196c5ecf1ce75c'},
 '3.9.5':{'archive_sha256':'d1936033a2ce93fbd8171489e04e4b6ea525bd3f90dc19298b17c561da55b31d','exe_sha256':'5ed3e0cb613d9f3ad49c5ad864e015a755bc10a89625eddebddc5f0c8b0c96b2'},
 '3.9.6':{'archive_sha256':'11c6c4d9757dedf836b037446fe12b53fcc2d28b48f071db9937cd0fec4aa020','exe_sha256':'6b1d61544df7b89f0eda306521ddea143d7d12ae278a553a7f74f2ffd8d17236'},
}

def base_directory():return Path(os.environ['LOCALAPPDATA'])/'Mining/Pearl'

def descriptor(version):
    if version not in CATALOG:raise ValueError('Versão ainda não revisada pelo HashPilot; atualize o aplicativo antes de instalar esse minerador.')
    folder='SRBMiner-Multi-'+version.replace('.','-')
    return {**CATALOG[version],'version':version,'folder':folder,'asset':folder+'-win64.zip',
        'url':f'https://github.com/doktor83/SRBMiner-Multi/releases/download/{version}/{folder}-win64.zip'}

def read(path):
    try:
        data=json.loads(Path(path).read_text(encoding='utf-8-sig'))
        return data if isinstance(data,dict) else {}
    # Arquivo ausente, em branco ou meio gravado por outro processo vale como estado vazio.
    except (OSError,ValueError):return {}

def selected_version(base=None):
    record=read(Path(base or base_directory())/'miner-install.json')
    version=record.get('version',DEFAULT_VERSION);descriptor(version)
    return version

def executable(version,base=None,verify=True):
    item=descriptor(version);base=Path(base or base_directory()).resolve()
    target=base/item['folder']/'SRBMiner-MULTI.exe'
    # Never execute outside the fixed installation directory through a junction.
    if target.resolve()!=target:raise ValueError('Caminho redirecionado do minerador recusado')
    if verify:
        try:valid=target.is_file() and hashlib.sha256(target.read_bytes()).hexdigest()==item['exe_sha256']
        except OSError:valid=False
        if not valid:raise ValueError('Executável ausente, bloqueado ou SHA-256 divergente. Confira o Histórico de proteção do Windows; nenhuma exceção será criada automaticamente. A versão atual foi preservada se a ativação ainda não começou.')
    return target

def active_executable(base=None,verify=True):return executable(selected_version(base),base,verify)

def latest(current=DEFAULT_VERSION,opener=urllib.request.urlopen):
    request=urllib.request.Request(API_URL,headers={'User-Agent':'HashPilot','Accept':'application/vnd.github+json'})
    with opener(request,timeout=20) as response:
        payload=json.loads(response.read(1024*1024))
    version=str(payload.get('tag_name','')).removeprefix('v')
    if not re.fullmatch(r'\d+\.\d+\.\d+',version) or payload.get('draft') or payload.get('prerelease'):
        raise ValueError('Release estável oficial não confirmada')
    newer=tuple(map(int,version.split('.')))>tuple(map(int,current.split('.')))
    item=descriptor(version) if version in CATALOG else None
    asset=next((a for a in payload.get('assets',[]) if item and a.get('name')==item['asset']),None)
    compatible=bool(item and asset and asset.get('browser_download_url')==item['url'] and asset.get('digest')=='sha256:'+item['archive_sha256'])
    return {'version':version,'current':current,'newer':newer,'installable':compatible,
        'url':RELEASES_URL+'/tag/'+version,'notes':str(payload.get('body',''))[:6000],'checked_at':time.time()}

class MinerUpdateChecker:
    def __init__(self,state_dir):
        self.path=Path(state_dir)/'miner-release-check.json';self.results=queue.Queue();self.busy=False;self.offered=set()
        try:cached=read(self.path);stamp=float(cached.get('checked_at',0))
        except (OSError,ValueError,TypeError):stamp=0
        self.next_check=stamp+6*3600 if 0<=time.time()-stamp<=6*3600 else 0

    def start(self):
        if self.busy or time.time()<self.next_check:return False
        self.busy=True;self.next_check=time.time()+6*3600
        def work():
            try:
                result=latest(selected_version());atomic_json(self.path,result);self.results.put(result)
            except (OSError,ValueError,RuntimeError) as error:
                self.next_check=time.time()+3600
                self.results.put({'error':str(error)[:200]})
            finally:self.busy=False
        threading.Thread(target=work,daemon=True,name='miner-release-check').start()
        return True

def stage(version,base=None,opener=urllib.request.urlopen):
    from contribution import ProxyLease
    base=Path(base or base_directory());base.mkdir(parents=True,exist_ok=True)
    lease=ProxyLease(base/'miner-package-owner.json')
    try:return _stage(version,base,opener)
    finally:lease.close()

def _stage(version,base=None,opener=urllib.request.urlopen):
    """Download without stopping mining; only extract the verified executable."""
    item=descriptor(version);base=Path(base or base_directory()).resolve();base.mkdir(parents=True,exist_ok=True)
    target=executable(version,base,verify=False)
    if target.is_file():
        try:return executable(version,base)
        except ValueError:raise ValueError('Instalação existente divergente; arquivo preservado para análise')
    saved_archive=base/item['asset']
    if saved_archive.resolve()!=saved_archive:raise ValueError('Arquivo redirecionado recusado')
    if saved_archive.is_file():
        if saved_archive.stat().st_size>100*1024*1024:raise ValueError('Pacote excedeu o tamanho permitido')
        data=saved_archive.read_bytes()
        if hashlib.sha256(data).hexdigest()!=item['archive_sha256']:
            raise ValueError('SHA-256 do pacote local divergente; arquivo preservado para análise')
        return _extract_verified(version,base,item,target,data)
    # Download para a memória, nunca para %TEMP%: o Defender bloqueia a leitura do ZIP do
    # SRBMiner gravado lá (WinError 225). Só o pacote já conferido vai para a pasta do minerador.
    chunks=[];digest=hashlib.sha256();size=0
    request=urllib.request.Request(item['url'],headers={'User-Agent':'HashPilot'})
    with opener(request,timeout=90) as response:
        while block:=response.read(1024*1024):
            size+=len(block)
            if size>100*1024*1024:raise ValueError('Pacote excedeu o tamanho permitido')
            digest.update(block);chunks.append(block)
    if digest.hexdigest()!=item['archive_sha256']:raise ValueError('SHA-256 do pacote divergente; nada instalado')
    archive_copy=saved_archive.with_suffix('.download')
    if archive_copy.resolve()!=archive_copy:raise ValueError('Arquivo temporário redirecionado recusado')
    data=b''.join(chunks);del chunks
    archive_copy.write_bytes(data);archive_copy.replace(saved_archive)
    return _extract_verified(version,base,item,target,data)

def _extract_verified(version,base,item,target,data):
    import io
    with zipfile.ZipFile(io.BytesIO(data)) as package:
        name=item.get('archive_member',item['folder']+'/SRBMiner-MULTI.exe')
        members=[entry for entry in package.infolist() if entry.filename==name]
        if len(members)!=1 or members[0].file_size>100*1024*1024:raise ValueError('Executável único não confirmado no pacote')
        binary=package.read(members[0])
    if hashlib.sha256(binary).hexdigest()!=item['exe_sha256']:raise ValueError('SHA-256 do executável divergente')
    target.parent.mkdir(parents=True,exist_ok=True)
    partial=target.with_suffix('.download')
    if partial.resolve()!=partial:raise ValueError('Arquivo temporário redirecionado recusado')
    partial.write_bytes(binary);partial.replace(target)
    return executable(version,base)

def select(version,base=None):
    base=Path(base or base_directory());executable(version,base)
    old=selected_version(base)
    atomic_json(base/'miner-install.json',{'version':version,'previous_version':old,'selected_at':time.time()})

def request_activation(version,state_dir):
    from rig import write_request
    descriptor(version);registry=read(Path(state_dir)/'rig-manager.json')
    if not registry.get('ready') or not 0<=time.time()-registry.get('sampled_at',0)<=15:
        raise RuntimeError('Inicie o serviço do rig antes de ativar. O pacote já preparado será preservado.')
    if 'miner_update_v1' not in registry.get('capabilities',[]):
        raise RuntimeError('Atualize o serviço pela Central de operação antes de ativar este minerador.')
    request=write_request(state_dir,'miner_update',version=version)
    return request['id']

def main():
    parser=argparse.ArgumentParser();parser.add_argument('--path',action='store_true');args=parser.parse_args()
    if args.path:print(active_executable())

if __name__=='__main__':main()
