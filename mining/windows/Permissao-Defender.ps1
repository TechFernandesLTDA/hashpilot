# Optional, administrator-confirmed exclusion for one pinned miner executable.
[CmdletBinding()]
param([ValidateSet('Add','Remove')][string]$Action='Add',[string]$UserLocalAppData=$env:LOCALAPPDATA,[ValidateSet('3.8.0','3.8.1','3.8.3','3.8.4','3.8.6','3.8.7','3.8.9','3.9.2','3.9.3','3.9.4','3.9.5','3.9.6')][string]$Version='3.8.0')
$ErrorActionPreference='Stop'
$UserLocalAppData=[IO.Path]::GetFullPath($UserLocalAppData)
if($UserLocalAppData -notmatch '^[A-Za-z]:\\' -or $UserLocalAppData.Contains('"')){throw 'AppData local invalido.'}

function Assert-NoReparsePoint([string]$Path) {
    $current=[IO.Path]::GetFullPath($Path)
    while($current){
        if(Test-Path -LiteralPath $current){
            if((Get-Item -LiteralPath $current -Force).Attributes -band [IO.FileAttributes]::ReparsePoint){throw 'Caminho redirecionado (link/junction) recusado.'}
        }
        $parent=Split-Path -Parent $current
        if($parent -eq $current){break};$current=$parent
    }
}

function Get-MinerVersion {
    if(-not $Version){return '3.8.0'}
    if($Version -notin @('3.8.0','3.8.1','3.8.3','3.8.4','3.8.6','3.8.7','3.8.9','3.9.2','3.9.3','3.9.4','3.9.5','3.9.6')){throw 'Versao nao permitida'}
    return $Version
}

function Get-VerifiedMinerTarget {
    $Version=Get-MinerVersion
    $exeHash=if($Version -eq '3.9.6'){'6b1d61544df7b89f0eda306521ddea143d7d12ae278a553a7f74f2ffd8d17236'}elseif($Version -eq '3.9.5'){'5ed3e0cb613d9f3ad49c5ad864e015a755bc10a89625eddebddc5f0c8b0c96b2'}elseif($Version -eq '3.9.4'){'b8153feee64758dcaa3ff980699878b3c360d1ece0ad523f34196c5ecf1ce75c'}elseif($Version -eq '3.9.3'){'09bfaf6ed74434aaff4378e325b0617a33330060addb6d04677656374459a7fe'}elseif($Version -eq '3.9.2'){'a0c8f148031ec6116dedebf93b1914b2e7119538610761569396897b9cb9dd8b'}elseif($Version -eq '3.8.9'){'9d1da3dc8697480d468244bb8e46e2e2a9e432f551454384023c9fdb7267dbb3'}elseif($Version -eq '3.8.7'){'dde3740fd6ee9e7fd3832edd98c9fb838df2344ef05b5ecbcd87997dfb5d3348'}elseif($Version -eq '3.8.6'){'d072fc7012fe1d56f27253d7e41931afd0e3df349fbcc947f2243151baa6ab29'}elseif($Version -eq '3.8.4'){'5d235cfa8ff75659f5264817a356e689e087eb0f9b94218a80c5a3f25ffd1171'}elseif($Version -eq '3.8.3'){'1a58995232c96501a8c17139db5404527d9ec0b57863ae03605dd477e181ffdf'}elseif($Version -eq '3.8.1'){'2f7e60a17fcc65ddd3c7f5821666a6ae11ef6c1f2c95331bb7e46793c032b688'}else{'6eb4e0bc37d65fdf7644ab620737e14f4c7dfa9666acde43d5f38ab1e9094ac1'}
    $archiveHash=if($Version -eq '3.9.6'){'11c6c4d9757dedf836b037446fe12b53fcc2d28b48f071db9937cd0fec4aa020'}elseif($Version -eq '3.9.5'){'d1936033a2ce93fbd8171489e04e4b6ea525bd3f90dc19298b17c561da55b31d'}elseif($Version -eq '3.9.4'){'5b6e29e7053dd41ce0fd50f6026f0379117b643ef6b17def677bfcedf9feb81b'}elseif($Version -eq '3.9.3'){'68096f2175bcf3b81b7d27cd1b4a3a2df73822673476dd3b554ff5f961aece49'}elseif($Version -eq '3.9.2'){'47ae0f8ad497ed1444b142f9420d45322bf31ff099df97552cd09d61ab3f86ba'}elseif($Version -eq '3.8.9'){'4bee6f04077b59275ff227864d2ebb231543c758480baf928446c011fe87b5f9'}elseif($Version -eq '3.8.7'){'cbfc6fa4daf22641e0f845922f8fbccff7ff1dc144af7316061bca06b76cfb1f'}elseif($Version -eq '3.8.6'){'d44aa90bf857e526805c95e153b8c089c2188dae5ba0c4fad83d516168fb424b'}elseif($Version -eq '3.8.4'){'68ec24cbe24e795dd4677e981967563dc7eaea21706289df6b4b0af667789baa'}elseif($Version -eq '3.8.3'){'92af8d2db5bc96df62825487e7f384b8ab04e5db26a634e29c2cd86dcbb87d0e'}elseif($Version -eq '3.8.1'){'16bd455557bd3698e004d1f6b5d19290b9b59e9f9c8ef9245acafdaeb2413e79'}else{'33eef5f8946259290013ce370a746a85f91c2bbcd81fcefa1aad904dd9a912f8'}
    $folder='SRBMiner-Multi-'+(Get-MinerVersion).Replace('.','-')
    $base=[IO.Path]::GetFullPath((Join-Path $UserLocalAppData 'Mining\Pearl'))
    $target=Join-Path $base ($folder+'\SRBMiner-MULTI.exe')
    Assert-NoReparsePoint $target
    if((Test-Path -LiteralPath $target) -and -not (Test-Path -LiteralPath $target -PathType Leaf)){throw 'O destino deve ser um arquivo, nunca uma pasta.'}
    if(Test-Path -LiteralPath $target -PathType Leaf){
        if((Get-FileHash -LiteralPath $target -Algorithm SHA256).Hash.ToLowerInvariant() -ne $exeHash){throw 'Executavel diferente do hash fixado. Excecao recusada.'}
    }else{
        $archive=Join-Path $base ($folder+'-win64.zip')
        Assert-NoReparsePoint $archive
        if(-not (Test-Path -LiteralPath $archive -PathType Leaf) -or (Get-FileHash -LiteralPath $archive -Algorithm SHA256).Hash.ToLowerInvariant() -ne $archiveHash){throw 'Arquivo ausente e pacote oficial verificado indisponivel. Excecao recusada.'}
    }
    return $target
}

function Set-MinerException([string]$Operation) {
    # Removal must remain possible even after the binary/package is removed.
    $target=Join-Path $UserLocalAppData ('Mining\Pearl\SRBMiner-Multi-'+(Get-MinerVersion).Replace('.','-')+'\SRBMiner-MULTI.exe')
    if($Operation -eq 'Add'){
        $target=Get-VerifiedMinerTarget
        Add-MpPreference -ExclusionPath $target -ErrorAction Stop
        if(@((Get-MpPreference).ExclusionPath) -notcontains $target){throw 'O Defender nao confirmou a excecao; uma politica pode ter impedido a alteracao.'}
    }elseif($Operation -eq 'Remove'){
        Remove-MpPreference -ExclusionPath $target -ErrorAction Stop
        if(@((Get-MpPreference).ExclusionPath) -contains $target){throw 'O Defender ainda informa a excecao; remocao nao confirmada.'}
    }else{throw 'Operacao invalida.'}
}

try {
    $principal=[Security.Principal.WindowsPrincipal]::new([Security.Principal.WindowsIdentity]::GetCurrent())
    if(-not $principal.IsInRole([Security.Principal.WindowsBuiltInRole]::Administrator)){
        $arguments='-NoProfile -ExecutionPolicy Bypass -File "'+$PSCommandPath+'" -Action '+$Action+' -Version '+$Version+' -UserLocalAppData "'+$UserLocalAppData+'"'
        $child=Start-Process -FilePath (Join-Path $env:WINDIR 'System32\WindowsPowerShell\v1.0\powershell.exe') -ArgumentList $arguments -Verb RunAs -WindowStyle Hidden -Wait -PassThru
        exit $child.ExitCode
    }
    Add-Type -AssemblyName System.Windows.Forms
    $verb=if($Action -eq 'Add'){'ADICIONAR'}else{'REMOVER'}
    $target=Join-Path $UserLocalAppData ('Mining\Pearl\SRBMiner-Multi-'+(Get-MinerVersion).Replace('.','-')+'\SRBMiner-MULTI.exe')
    $warning="$verb excecao local para este caminho?`n`n$target`n`nUma deteccao nao confirma falso positivo. O hash oficial nao garante seguranca. A excecao dispensa verificacao antivirus neste caminho, inclusive de substituicoes futuras. Nao desliga o Defender, nao restaura quarentena e nao inicia mineracao."
    $choice=[System.Windows.Forms.MessageBox]::Show($warning,'HashPilot - permissao do administrador',[System.Windows.Forms.MessageBoxButtons]::YesNo,[System.Windows.Forms.MessageBoxIcon]::Warning,[System.Windows.Forms.MessageBoxDefaultButton]::Button2)
    if($choice -ne [System.Windows.Forms.DialogResult]::Yes){exit 2}
    Set-MinerException $Action
    [System.Windows.Forms.MessageBox]::Show('Alteracao confirmada pelo Defender. Nenhum arquivo foi restaurado e nenhum minerador foi iniciado.','HashPilot')|Out-Null
}catch{
    Add-Type -AssemblyName System.Windows.Forms
    [System.Windows.Forms.MessageBox]::Show(('Permissao nao aplicada/confirmada: '+$_.Exception.Message),'HashPilot')|Out-Null
    exit 1
}
