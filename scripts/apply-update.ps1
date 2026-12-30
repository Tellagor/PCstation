$ErrorActionPreference = 'Stop'
$exe = $env:PCS_TARGET
$file = $env:PCS_FILE
$backup = $file + '.backup'
$parent = Get-Process -Id ([int]$env:PCS_PID) -ErrorAction SilentlyContinue
$env:PCS_READY = [guid]::NewGuid().ToString('N')
$ready = [Threading.EventWaitHandle]::new($false, 'ManualReset', ('Local\PCstation.Update.' + $env:PCS_READY))
$start = [Diagnostics.ProcessStartInfo]::new()
$start.FileName = $exe
$start.WorkingDirectory = [IO.Path]::GetDirectoryName($exe)
$start.UseShellExecute = $false
if ($env:PCS_BACKGROUND -eq '1') { $start.Arguments = '--background' }
$env:PCSTATION_ROLLBACK = $null
if ([IO.File]::Exists($backup)) { throw 'Existing backup' }
[Console]::WriteLine('ready')
[Console]::Out.Flush()
if ($parent -and !$parent.WaitForExit(30000)) { exit 1 }
$installed = $false
$child = $null
try {
    $stream = [IO.File]::OpenRead($file)
    $sha = [Security.Cryptography.SHA256]::Create()
    try { $hash = [BitConverter]::ToString($sha.ComputeHash($stream)).Replace('-', '') }
    finally { $stream.Dispose(); $sha.Dispose() }
    if ($hash -ne $env:PCS_HASH) { throw 'Invalid checksum' }
    [IO.File]::Replace($file, $exe, $backup, $true)
    $installed = $true
    $child = [Diagnostics.Process]::Start($start)
    for ($i = 0; $i -lt 180; $i++) {
        if ($ready.WaitOne(250)) {
            try { [IO.File]::Delete($backup) } catch {}
            exit 0
        }
        if ($child.HasExited) { break }
    }
    throw 'Startup failed'
} catch {
    try { [Console]::Error.WriteLine($_.Exception.ToString()) } catch {}
    if ($child -and !$child.HasExited) {
        $child.Kill()
        $child.WaitForExit()
    }
    if ($installed) { [IO.File]::Replace($backup, $exe, $file, $true) }
    $env:PCS_READY = $null
    $env:PCSTATION_ROLLBACK = '1'
    [void][Diagnostics.Process]::Start($start)
    try { [IO.File]::Delete($file) } catch {}
    exit 1
}
