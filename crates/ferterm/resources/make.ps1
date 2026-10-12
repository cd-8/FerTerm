# FerTerm's icon, and the resources that put it into ferterm.exe.
#
# The icon is drawn here: this file is what it is made from. Running
#
#     powershell -NoProfile -ExecutionPolicy Bypass -File crates\ferterm\resources\make.ps1
#
# writes, next to this file:
#
#   ferterm.ico  the icon, at 16, 20, 24, 32, 40, 48, 64 and 256 pixels;
#   ferterm.res  those pictures again, and what the program says of itself
#                (its name and its version), in the form the linker takes.
#                build.rs hands it over.
#
# Both are kept in the repository, so that building the program needs
# neither this script nor a resource compiler. Run it again after changing
# the drawing, and after changing the version in Cargo.toml, which
# ferterm.res repeats: the build stops when the two differ.
#
# It needs what Windows comes with (Windows PowerShell 5.1 and
# System.Drawing) and cargo, which it asks for the version. Run twice on
# the same sources, it writes the same bytes.
#
# With -Pictures <folder>, every size is saved there as a PNG as well, to
# look at.
#
# Keep this file plain ASCII: Windows PowerShell misreads anything else.

param([string]$Pictures)

$ErrorActionPreference = "Stop"
Add-Type -AssemblyName System.Drawing

# --- What the icon shows ------------------------------------------------------
#
# A prompt with a cursor after it, on a dark tile: a chevron, and for the
# cursor the section of an iron beam, which is what "fer" is and what a
# cursor of that shape is named after. The colours are those of the default
# theme: its background for the tile, its accent for the chevron, its text
# for the beam. A ring in the accent colour sets the tile off from a dark
# taskbar.

$Background = "#0C0C0C"
$Accent = "#4C9AE8"
$Text = "#CCCCCC"

# Every size is drawn from numbers of its own, in pixels of that size, and
# none is another one scaled: its straight edges are at whole pixels, so
# they are sharp, and the small sizes are bolder for their size than the
# large ones, which have room to spare around the shapes.
#
#   tile     how far in from the picture's sides it is, the radius of its
#            corners, how wide its ring is, and the radius of the corners
#            inside the ring. At the small sizes that radius is less than a
#            ring of one width would have, which keeps the ring from fading
#            in the corners.
#   chevron  its left end, the row its point is on, how far it reaches
#            above and below that row, and how wide its strokes are,
#            measured across.
#   beam     its left and top, its width and height, how thick its flanges
#            are, and how much narrower its web is on each side.
$Sizes = @(
    #  size  tile                chevron           beam
    @(16,    0,  3.5,  1,  1.5,  2,  8,   4,  3,   10,  3,  4,  10,  2,  1),
    @(20,    0,  4.5,  1,  2.5,  2,  10,  5,  4,   13,  4,  5,  12,  2,  1),
    @(24,    0,  5.5,  1,  3.5,  2,  12,  6,  5,   15,  5,  7,  14,  3,  2),
    @(32,    1,  6,    2,  4,    4,  16,  8,  6,   21,  6,  7,  20,  3,  2),
    @(40,    1,  8,    2,  6,    6,  20,  9,  6,   24,  8,  10, 24,  4,  3),
    @(48,    2,  9,    2,  7,    7,  24,  11, 7,   30,  10, 11, 28,  5,  3),
    @(64,    2,  13,   3,  10,   11, 32,  14, 9,   39,  14, 14, 36,  7,  4),
    @(256,   12, 50,   10, 40,   46, 128, 52, 36,  154, 60, 56, 136, 28, 16)
)

# Up to this size the chevron's strokes go down in steps of whole pixels,
# one down for one across. A smooth diagonal that thin is half-covered
# pixels along both its sides, which is a blur.
$SteppedUpTo = 24

# --- Drawing ------------------------------------------------------------------

function Get-Brush([string]$Colour) {
    New-Object System.Drawing.SolidBrush ([System.Drawing.ColorTranslator]::FromHtml($Colour))
}

function Fill-Rectangle($Graphics, [string]$Colour, [double]$X, [double]$Y, [double]$Width, [double]$Height) {
    $brush = Get-Brush $Colour
    $Graphics.FillRectangle($brush, [single]$X, [single]$Y, [single]$Width, [single]$Height)
    $brush.Dispose()
}

# A square with round corners.
function Fill-Tile($Graphics, [string]$Colour, [double]$X, [double]$Y, [double]$Side, [double]$Radius) {
    $across = [single](2 * $Radius)
    $far = [single]($Side - 2 * $Radius)
    $path = New-Object System.Drawing.Drawing2D.GraphicsPath
    $path.AddArc([single]$X, [single]$Y, $across, $across, 180, 90)
    $path.AddArc([single]$X + $far, [single]$Y, $across, $across, 270, 90)
    $path.AddArc([single]$X + $far, [single]$Y + $far, $across, $across, 0, 90)
    $path.AddArc([single]$X, [single]$Y + $far, $across, $across, 90, 90)
    $path.CloseFigure()
    $brush = Get-Brush $Colour
    $Graphics.FillPath($brush, $path)
    $brush.Dispose()
    $path.Dispose()
}

# The icon at one size, from that size's row of numbers.
function New-Picture($Numbers) {
    $size, $inset, $radius, $ring, $inner, $left, $middle, $reach, $stroke, $x, $y, $width, $height, $flange, $notch = $Numbers
    $bitmap = New-Object System.Drawing.Bitmap $size, $size, ([System.Drawing.Imaging.PixelFormat]::Format32bppArgb)
    $graphics = [System.Drawing.Graphics]::FromImage($bitmap)
    $graphics.SmoothingMode = [System.Drawing.Drawing2D.SmoothingMode]::AntiAlias
    # A pixel is the square between two whole numbers each way, so a shape
    # with its edges at whole numbers covers whole pixels.
    $graphics.PixelOffsetMode = [System.Drawing.Drawing2D.PixelOffsetMode]::Half
    $graphics.Clear([System.Drawing.Color]::Transparent)

    $side = $size - 2 * $inset
    Fill-Tile $graphics $Accent $inset $inset $side $radius
    Fill-Tile $graphics $Background ($inset + $ring) ($inset + $ring) ($side - 2 * $ring) $inner

    if ($size -le $SteppedUpTo) {
        for ($row = 0; $row -lt $reach; $row++) {
            Fill-Rectangle $graphics $Accent ($left + $row) ($middle - $reach + $row) $stroke 1
            Fill-Rectangle $graphics $Accent ($left + $row) ($middle + $reach - 1 - $row) $stroke 1
        }
    } else {
        $top = $middle - $reach
        $bottom = $middle + $reach
        $corners = @(
            $left, $top, ($left + $stroke), $top, ($left + $stroke + $reach), $middle,
            ($left + $stroke), $bottom, $left, $bottom, ($left + $reach), $middle
        )
        $points = New-Object 'System.Drawing.PointF[]' 6
        for ($i = 0; $i -lt 6; $i++) {
            $points[$i] = New-Object System.Drawing.PointF ([single]$corners[2 * $i]), ([single]$corners[2 * $i + 1])
        }
        $brush = Get-Brush $Accent
        $graphics.FillPolygon($brush, $points)
        $brush.Dispose()
    }

    Fill-Rectangle $graphics $Text $x $y $width $flange
    Fill-Rectangle $graphics $Text $x ($y + $height - $flange) $width $flange
    Fill-Rectangle $graphics $Text ($x + $notch) ($y + $flange) ($width - 2 * $notch) ($height - 2 * $flange)

    $graphics.Dispose()
    return $bitmap
}

# --- The pictures as an icon holds them -----------------------------------------

function Write-Padding($Writer) {
    while ($Writer.BaseStream.Position % 4 -ne 0) { $Writer.Write([byte]0) }
}

# A picture as the bytes an icon keeps of it: a PNG file at 256 pixels, and
# below that a bitmap without its file header, bottom row first, each pixel
# as blue, green, red and alpha, followed by a mask of one bit a pixel that
# is set where the picture is clear.
function Get-Image($Bitmap) {
    $size = $Bitmap.Width
    $stream = New-Object System.IO.MemoryStream
    if ($size -ge 256) {
        $Bitmap.Save($stream, [System.Drawing.Imaging.ImageFormat]::Png)
        return , $stream.ToArray()
    }

    $area = New-Object System.Drawing.Rectangle 0, 0, $size, $size
    $locked = $Bitmap.LockBits($area, [System.Drawing.Imaging.ImageLockMode]::ReadOnly, [System.Drawing.Imaging.PixelFormat]::Format32bppArgb)
    $pixels = New-Object byte[] (4 * $size * $size)
    [System.Runtime.InteropServices.Marshal]::Copy($locked.Scan0, $pixels, 0, $pixels.Length)
    $Bitmap.UnlockBits($locked)

    $maskRow = 4 * [int][Math]::Floor(($size + 31) / 32)
    $mask = New-Object byte[] ($maskRow * $size)
    for ($row = 0; $row -lt $size; $row++) {
        for ($column = 0; $column -lt $size; $column++) {
            $at = 4 * ($row * $size + $column)
            if ($pixels[$at + 3] -eq 0) {
                # A clear pixel has no colour, whatever it was cleared with.
                $pixels[$at] = 0; $pixels[$at + 1] = 0; $pixels[$at + 2] = 0
                $bit = ($size - 1 - $row) * $maskRow + [int][Math]::Floor($column / 8)
                $mask[$bit] = $mask[$bit] -bor (0x80 -shr ($column % 8))
            }
        }
    }

    $writer = New-Object System.IO.BinaryWriter $stream
    $writer.Write([uint32]40)                               # the size of this header
    $writer.Write([int32]$size)
    $writer.Write([int32](2 * $size))                       # the picture and its mask
    $writer.Write([uint16]1)
    $writer.Write([uint16]32)                               # bits a pixel
    $writer.Write([uint32]0)                                # not compressed
    $writer.Write([uint32]($pixels.Length + $mask.Length))
    $writer.Write([uint32]0); $writer.Write([uint32]0)
    $writer.Write([uint32]0); $writer.Write([uint32]0)
    for ($row = $size - 1; $row -ge 0; $row--) { $writer.Write($pixels, 4 * $row * $size, 4 * $size) }
    $writer.Write($mask)
    return , $stream.ToArray()
}

# What an icon says of one of its pictures, in its file and in a program's
# resources alike, up to where each says where the picture is.
function Write-Entry($Writer, [int]$Size, [int]$Length) {
    # A byte each, in which 0 stands for 256.
    $Writer.Write([byte]($Size % 256))
    $Writer.Write([byte]($Size % 256))
    $Writer.Write([byte]0)                                  # no palette
    $Writer.Write([byte]0)
    $Writer.Write([uint16]1)
    $Writer.Write([uint16]32)                               # bits a pixel
    $Writer.Write([uint32]$Length)
}

# The icon as a file: a list of its pictures, each with where it starts,
# and then the pictures.
function Get-IconFile($Images) {
    $stream = New-Object System.IO.MemoryStream
    $writer = New-Object System.IO.BinaryWriter $stream
    $writer.Write([uint16]0)
    $writer.Write([uint16]1)                                # an icon, not a cursor
    $writer.Write([uint16]$Images.Count)
    $start = 6 + 16 * $Images.Count
    foreach ($image in $Images) {
        Write-Entry $writer $image.Size $image.Bytes.Length
        $writer.Write([uint32]$start)
        $start += $image.Bytes.Length
    }
    foreach ($image in $Images) { $writer.Write([byte[]]$image.Bytes) }
    return , $stream.ToArray()
}

# --- The resources of the executable -----------------------------------------
#
# A .res file is resources one after the other, each a header that says
# what it is and then its bytes. Three kinds are written: one for each
# picture, one that lists the pictures and so is the icon, and one for the
# version.

$PictureKind = 3
$IconKind = 14
$VersionKind = 16

# The number the icon has among the program's resources, which is what the
# program asks for it by: `RESOURCE` in src\app\window\icon.rs is the same.
$IconNumber = 1

# The language everything is marked with, which a resource has to have:
# English of the United States, and Unicode for the text.
$Language = 0x0409
$Unicode = 1200

function Write-Resource($Writer, [int]$Kind, [int]$Number, [int]$Flags, [byte[]]$Bytes) {
    $Writer.Write([uint32]$Bytes.Length)
    $Writer.Write([uint32]32)                               # the size of this header
    $Writer.Write([uint16]0xFFFF); $Writer.Write([uint16]$Kind)
    $Writer.Write([uint16]0xFFFF); $Writer.Write([uint16]$Number)
    $Writer.Write([uint32]0)
    $Writer.Write([uint16]$Flags)
    $Writer.Write([uint16]$Language)
    $Writer.Write([uint32]0); $Writer.Write([uint32]0)
    $Writer.Write($Bytes)
    Write-Padding $Writer
}

function Get-Wide([string]$Text) {
    return , [System.Text.Encoding]::Unicode.GetBytes($Text + [char]0)
}

# Starts a block of the version resource, which is a tree of them: each has
# its length, the length and kind of its value, its name, its value, and
# then the blocks inside it. Returns where the block starts, for Close-Block.
function Open-Block($Writer, [string]$Name, [int]$ValueLength, [bool]$IsText) {
    Write-Padding $Writer
    $start = $Writer.BaseStream.Position
    $Writer.Write([uint16]0)                                # its length, by Close-Block
    $Writer.Write([uint16]$ValueLength)
    $Writer.Write([uint16]$(if ($IsText) { 1 } else { 0 }))
    $Writer.Write((Get-Wide $Name))
    Write-Padding $Writer
    return $start
}

function Close-Block($Writer, [long]$Start) {
    $end = $Writer.BaseStream.Position
    $Writer.BaseStream.Position = $Start
    $Writer.Write([uint16]($end - $Start))
    $Writer.BaseStream.Position = $end
}

# What the program says of itself, which Explorer shows among a file's
# details and Task Manager lists a running program by. `Numbers` is the
# version as four numbers and `Says` is pairs of a name and a text.
function Get-VersionResource([int[]]$Numbers, $Says) {
    $stream = New-Object System.IO.MemoryStream
    $writer = New-Object System.IO.BinaryWriter $stream
    $all = Open-Block $writer "VS_VERSION_INFO" 52 $false
    $writer.Write([uint32]0xFEEF04BDL)                      # what marks these numbers
    $writer.Write([uint32]0x00010000)                       # and their layout
    foreach ($of in "file", "product") {
        $writer.Write([uint16]$Numbers[1]); $writer.Write([uint16]$Numbers[0])
        $writer.Write([uint16]$Numbers[3]); $writer.Write([uint16]$Numbers[2])
    }
    $writer.Write([uint32]0x3F)                             # which flags mean something
    $writer.Write([uint32]0)                                # none of them is set
    $writer.Write([uint32]0x00040004)                       # for 32-bit Windows and later
    $writer.Write([uint32]1)                                # a program
    $writer.Write([uint32]0)
    $writer.Write([uint32]0); $writer.Write([uint32]0)      # no date

    # The names below are the ones Windows looks for. PowerShell takes a
    # variable's name in either case for the same one, so none here is
    # called what a setting above is.
    $strings = Open-Block $writer "StringFileInfo" 0 $true
    $table = Open-Block $writer ("{0:X4}{1:X4}" -f $Language, $Unicode) 0 $true
    foreach ($pair in $Says) {
        $string = Open-Block $writer $pair[0] ($pair[1].Length + 1) $true
        $writer.Write((Get-Wide $pair[1]))
        Close-Block $writer $string
    }
    Close-Block $writer $table
    Close-Block $writer $strings

    $variables = Open-Block $writer "VarFileInfo" 0 $true
    $translation = Open-Block $writer "Translation" 4 $false
    $writer.Write([uint16]$Language); $writer.Write([uint16]$Unicode)
    Close-Block $writer $translation
    Close-Block $writer $variables
    Close-Block $writer $all
    return , $stream.ToArray()
}

function Get-Resources($Images, [int[]]$Numbers, $Says) {
    $stream = New-Object System.IO.MemoryStream
    $writer = New-Object System.IO.BinaryWriter $stream
    # A header of a resource of no kind and no bytes, which is how every
    # such file starts.
    $writer.Write([byte[]](0, 0, 0, 0, 32, 0, 0, 0, 0xFF, 0xFF, 0, 0, 0xFF, 0xFF, 0, 0))
    $writer.Write((New-Object byte[] 16))

    $list = New-Object System.IO.MemoryStream
    $entries = New-Object System.IO.BinaryWriter $list
    $entries.Write([uint16]0)
    $entries.Write([uint16]1)
    $entries.Write([uint16]$Images.Count)
    $number = 1
    foreach ($image in $Images) {
        Write-Resource $writer $PictureKind $number 0x1010 $image.Bytes
        Write-Entry $entries $image.Size $image.Bytes.Length
        $entries.Write([uint16]$number)
        $number++
    }
    Write-Resource $writer $IconKind $IconNumber 0x1030 $list.ToArray()
    Write-Resource $writer $VersionKind 1 0x0030 (Get-VersionResource $Numbers $Says)
    return , $stream.ToArray()
}

# --- What is written ------------------------------------------------------------

$here = $PSScriptRoot

# The program's own name and version, as cargo has them.
$manifest = Join-Path (Split-Path -Parent $here) "Cargo.toml"
$answer = & cargo metadata --no-deps --format-version 1 --manifest-path $manifest
if ($LASTEXITCODE -ne 0) { throw "cargo did not say what the version is" }
$package = (($answer -join "") | ConvertFrom-Json).packages | Where-Object { $_.name -eq "ferterm" }
$version = [string]$package.version
if ($version -notmatch '^(\d+)\.(\d+)\.(\d+)') { throw "'$version' is not a version" }
$numbers = @([int]$Matches[1], [int]$Matches[2], [int]$Matches[3], 0)

$says = @(
    @("FileDescription", "FerTerm"),
    @("FileVersion", $version),
    @("InternalName", $package.name),
    @("OriginalFilename", ($package.name + ".exe")),
    @("ProductName", "FerTerm"),
    @("ProductVersion", $version)
)

$images = @()
foreach ($row in $Sizes) {
    $bitmap = New-Picture $row
    if ($Pictures) {
        New-Item -ItemType Directory -Force $Pictures | Out-Null
        $bitmap.Save((Join-Path $Pictures ("ferterm-{0}.png" -f $bitmap.Width)), [System.Drawing.Imaging.ImageFormat]::Png)
    }
    $images += @{ Size = $bitmap.Width; Bytes = (Get-Image $bitmap) }
    $bitmap.Dispose()
}

$icon = Get-IconFile $images
[System.IO.File]::WriteAllBytes((Join-Path $here "ferterm.ico"), $icon)
$resources = Get-Resources $images $numbers $says
[System.IO.File]::WriteAllBytes((Join-Path $here "ferterm.res"), $resources)
Write-Output ("ferterm.ico: {0} pictures, {1} bytes" -f $images.Count, $icon.Length)
Write-Output ("ferterm.res: version {0}, {1} bytes" -f $version, $resources.Length)
