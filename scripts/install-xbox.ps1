$ErrorActionPreference = 'Stop'
if ((Get-Service -Name ViGEmBus -ErrorAction SilentlyContinue).Status -eq 'Running') {
    Write-Output 'ViGEmBus is already running.'
    return
}
$name = 'ViGEmBus_1.22.0_x64_x86_arm64.exe'
$folder = Join-Path $PSScriptRoot '..\target'
New-Item $folder -ItemType Directory -Force | Out-Null
$file = Join-Path $folder $name
if (!(Test-Path -LiteralPath $file)) {
    Invoke-WebRequest "https://github.com/nefarius/ViGEmBus/releases/download/v1.22.0/$name" -OutFile $file
}
if ((Get-FileHash -LiteralPath $file -Algorithm SHA256).Hash -ne '89220A7865076B342892F98865F3499FB7C4CFD673159E89D352C360FD014C6A') {
    throw 'Unexpected ViGEmBus installer checksum'
}
$sig = Get-AuthenticodeSignature -LiteralPath $file
if ($sig.Status -ne 'Valid' -or $sig.SignerCertificate.Subject -notlike 'CN=Nefarius Software Solutions e.U.,*') {
    throw 'Invalid installer signature'
}
$setup = Start-Process -FilePath $file -Verb RunAs -ArgumentList '/exenoui','/qn','/norestart' -WindowStyle Hidden -PassThru -Wait
if ($setup.ExitCode -eq 3010) { Write-Warning 'Restart Windows to finish installing ViGEmBus.'; return }
if ($setup.ExitCode -ne 0) { throw "ViGEmBus installer returned $($setup.ExitCode)" }
Get-Service -Name ViGEmBus | Select-Object Name,Status
