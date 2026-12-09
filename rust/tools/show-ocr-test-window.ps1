Add-Type -AssemblyName System.Windows.Forms,System.Drawing
$root = Split-Path (Split-Path $PSScriptRoot -Parent) -Parent
$frame = if ($env:MAYHEM_TEST_FRAME -eq 'fr') { 'mayhem-window-frame-fr.png' } else { 'mayhem-window-frame.png' }
$image = Join-Path $root ('docs\verify\' + $frame)
$form = New-Object System.Windows.Forms.Form
$form.Text = 'Mayhem OCR Test'
$form.ClientSize = New-Object System.Drawing.Size 1000,300
$form.FormBorderStyle = 'FixedSingle'
$form.TopMost = $true
$form.StartPosition = 'Manual'
$form.Location = New-Object System.Drawing.Point 150,150
$form.BackgroundImage = [System.Drawing.Image]::FromFile($image)
$form.BackgroundImageLayout = 'Stretch'
[System.Windows.Forms.Application]::Run($form)
