param([string]$Destination = "$PSScriptRoot\..\target\release\voice")
$ErrorActionPreference = 'Stop'
$cache = Join-Path $PSScriptRoot '..\target\voice-download'
New-Item $cache -ItemType Directory -Force | Out-Null
function Get-VerifiedVoiceFile($Url, $Name, $Checksum) {
    $file = Join-Path $cache $Name
    if (!(Test-Path $file) -or (Get-FileHash $file).Hash -ne $Checksum) {
        Invoke-WebRequest $Url -OutFile $file
    }
    if ((Get-FileHash $file).Hash -ne $Checksum) { throw "Invalid checksum for $Name" }
}
Get-VerifiedVoiceFile 'https://github.com/ggml-org/whisper.cpp/releases/download/b5907/whisper-bin-x64.zip' 'whisper.zip' 'ecca07b277d943e9b9f4712856a144b857271a6b333104e511e1988e80db582b'
Expand-Archive "$cache\whisper.zip" "$cache\bin" -Force
$cli = Get-ChildItem "$cache\bin" -Filter whisper-cli.exe -Recurse | Select-Object -First 1
if (!$cli) { throw 'Missing whisper-cli.exe' }
Get-VerifiedVoiceFile 'https://huggingface.co/ggerganov/whisper.cpp/resolve/main/ggml-base-q5_1.bin' 'model.bin' '422f1ae452ade6f30a004d7e5c6a43195e4433bc370bf23fac9cc591f01a8898'
New-Item $Destination -ItemType Directory -Force | Out-Null
Copy-Item $cli.FullName,"$($cli.Directory.FullName)\*.dll","$cache\model.bin" -Destination $Destination -Force
Get-ChildItem $Destination -Name