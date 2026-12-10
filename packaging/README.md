# The installer

An MSI for Windows that installs FerTerm for the user who runs it. It asks for
no administrator rights and is not signed.

## Building it

    powershell -NoProfile -ExecutionPolicy Bypass -File packaging\build-installer.ps1

That builds the release binary, restores the WiX Toolset, builds the package,
has Windows Installer's validation check it, and says where it is:

    target\installer\FerTerm-<version>-x64.msi

It needs cargo and the .NET SDK, version 6 or later. The WiX Toolset is a
.NET tool, pinned to 5.0.2 in `.config\dotnet-tools.json` and fetched from
nuget.org into the user's NuGet cache on the first run; nothing is installed
for it. Keep it at 5.0.2: from version 6 on, the toolset comes with a
maintenance fee as a condition of its use.

The version is the workspace's, from `Cargo.toml`. `-Exe <file>` packages a
`ferterm.exe` that is already built, and `-OutDir <folder>` writes the package
somewhere else.

Validation ends with two warnings, both meant:

- ICE61, because a package also replaces an installed FerTerm of its own
  version. The version stays the same from one build to the next for now.
- ICE91, because the program goes into the user's own folders whoever
  installs it. This package has no installation for all users.

Validation runs the package's rules through Windows Installer itself, on a
copy in the temporary folder. Nothing is installed by that, but Windows
Installer writes its usual two lines to the Application event log each time,
and they read "installed the product" and "Installation completed
successfully" all the same.

## What it installs

| What | Where |
|---|---|
| The program | `%LOCALAPPDATA%\Programs\FerTerm\ferterm.exe` |
| A Start menu entry, "FerTerm", that starts it in the user's home folder | `%APPDATA%\Microsoft\Windows\Start Menu\Programs\FerTerm.lnk` |
| What lets Win+R, `start ferterm` and `Start-Process ferterm` find it | `HKCU\Software\Microsoft\Windows\CurrentVersion\App Paths\ferterm.exe` |
| "Open in FerTerm" in the right-click menu of a folder, which starts FerTerm in it | `HKCU\Software\Classes\Directory\shell\FerTerm` |
| The same in the right-click menu of the background of a folder that is open | `HKCU\Software\Classes\Directory\Background\shell\FerTerm` |
| An entry among the installed apps, with the program's own icon | kept by Windows Installer |

`PATH` is not changed, so `ferterm` typed by itself in a shell is not found.

The two entries in Explorer's menus run `"%LOCALAPPDATA%\Programs\FerTerm\ferterm.exe" --cwd "<folder>"`,
with the folder that was clicked, or the one that is open, and have the
program's icon. They are the user's own, under `HKCU\Software\Classes`, which
Explorer reads besides the machine's classes, so nothing is written for all
users. On Windows 11 they are in the longer menu that "Show more options"
opens. They are removed with the program, key and everything under it.

Windows Installer keeps its own record of what it installed, as it does for
every package: for a user's package that is under `HKCU\Software\Microsoft\Installer`,
under the user's entry in `HKLM\SOFTWARE\Microsoft\Windows\CurrentVersion\Installer\UserData`,
a copy of the package in `C:\Windows\Installer`, and the icon in
`%APPDATA%\Microsoft\Installer`. It writes those itself and removes them with
the program.

## Installing and replacing

Double-click the package: there is nothing to answer, only Windows
Installer's progress window. Or, without a window and with a log:

    $msi = (Resolve-Path target\installer\FerTerm-0.1.0-x64.msi).Path
    Start-Process msiexec.exe -Wait -ArgumentList '/i', "`"$msi`"", '/qn', '/l*v', "`"$env:TEMP\ferterm-install.log`""

A package replaces the FerTerm that is installed when that one is older or of
the same version, and refuses when it is newer.

Close FerTerm first. A FerTerm that runs from the installed folder holds the
file that is to be replaced, and by Windows Installer's rules it is closed for
that, with the shells in it: without asking when the installation runs
without a window, and after asking otherwise. It is not started again.

## Removing it

In Settings, under Apps, Installed apps: FerTerm, Uninstall. Or:

    $installer = New-Object -ComObject WindowsInstaller.Installer
    foreach ($product in $installer.RelatedProducts('{6C1A59D5-CA83-4EFB-B47B-E12179392EF6}')) {
        Start-Process msiexec.exe -Wait -ArgumentList '/x', $product, '/qn', '/l*v', "`"$env:TEMP\ferterm-remove.log`""
    }

The first line asks Windows Installer which FerTerm is installed. Every build
of the package is a product of its own, so a package that was built since
cannot be used to remove the one that is installed.

## What is left alone

The installer never touches what FerTerm keeps for the user, neither when it
installs nor when it is removed:

- the config file, `%APPDATA%\ferterm\config.toml`
- the recordings, `%LOCALAPPDATA%\ferterm\recordings`

An installed FerTerm is not a portable one. FerTerm is portable where there is
a folder called `data` next to `ferterm.exe`: it keeps its config file in
`data\config.toml` and its recordings in `data\recordings`, and nothing in
`%APPDATA%` or `%LOCALAPPDATA%`. The installer makes no such folder, so what
it installs keeps its files in the places above. A folder made there by hand
is not the installer's, and is not removed with the program.

Removal takes away what the package put there and nothing else. A file that
something else put into `%LOCALAPPDATA%\Programs\FerTerm` stays, and the
folder with it. `%LOCALAPPDATA%\Programs` is removed only if nothing is left
in it.
