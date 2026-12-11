param([string]$Title = 'Mayhem OCR Test')
Add-Type -AssemblyName System.Windows.Forms,System.Drawing
$root = Split-Path (Split-Path $PSScriptRoot -Parent) -Parent
$mode = $env:MAYHEM_TEST_FRAME
$form = New-Object System.Windows.Forms.Form
$form.Text = $Title
if ($mode -eq 'real') {
  $image = Join-Path $root 'docs\verify\mayhem-real-frame.png'
  $form.FormBorderStyle = 'None'
  $form.WindowState = 'Maximized'
  $form.TopMost = $false
  $form.StartPosition = 'Manual'
  $form.Location = New-Object System.Drawing.Point 0,0
} else {
  $frame = if ($mode -eq 'fr') { 'mayhem-window-frame-fr.png' } elseif ($mode -eq 'two') { 'mayhem-window-frame-two.png' } else { 'mayhem-window-frame.png' }
  $image = Join-Path $root ('docs\verify\' + $frame)
  $form.ClientSize = New-Object System.Drawing.Size 1000,300
  $form.FormBorderStyle = 'FixedSingle'
  $form.TopMost = $true
  $form.StartPosition = 'Manual'
  $form.Location = New-Object System.Drawing.Point 150,150
}
$form.BackgroundImage = [System.Drawing.Image]::FromFile($image)
$form.BackgroundImageLayout = 'Stretch'
[System.Windows.Forms.Application]::Run($form)
