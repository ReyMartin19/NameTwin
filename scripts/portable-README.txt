NameTwin 1.0.0 - portable edition
===================================

WHAT THIS IS
NameTwin is a read-only Windows utility for finding duplicate and
similar file names. It has two modes:

  * Single folder  - pick one folder, NameTwin groups its files by
                     name so you can spot duplicates.
  * Batch compare  - pick a main folder and a batch folder, and it
                     reports which batch names already exist in main.

NameTwin NEVER changes your files. It cannot rename, move, copy or
delete anything. It only reads file names and writes the report you
ask it to export.


HOW TO RUN IT
Double-click NameTwin.exe. That is all - there is nothing to
install, no registry entry, no shortcut, and no background service.

You can put this file anywhere you like and run it from there,
including a USB stick, an external drive, or a network share. The
whole program is inside NameTwin.exe, so it also works with no
internet connection.


WHERE YOUR SETTINGS ARE STORED
NameTwin remembers the folders, noise words, fuzzy-matching and theme
choices you make. They are stored in a single text file:

  %APPDATA%\com.nametwin.desktop\settings.json

(That is normally C:\Users\<you>\AppData\Roaming\com.nametwin.desktop\
settings.json)

Deleting that file resets NameTwin to its defaults. Uninstalling
NameTwin does NOT delete it.


IF WINDOWS BLOCKS IT
Windows may show a blue "Windows protected your PC" screen, or
"NameTwin.exe is blocked", because this build is not digitally
signed. Unverified code gets an extra reputation check on Windows 11.

  1. Click "More info" on the blue screen.
  2. Click "Run anyway".

You only need to do this once per machine. If your organisation
blocks unapproved applications through Smart App Control or AppLocker,
ask your administrator to approve or sign the file.

To check the file has not been altered, compare its SHA-256 with the
value in SHA256SUMS.txt, for example with:

  certutil -hashfile NameTwin.exe SHA256


REQUIREMENTS
  * Windows 10 or Windows 11 (64-bit)
  * Microsoft Edge WebView2 Runtime

Windows 11 and Windows 10 (version 1803 and later) already include the
WebView2 runtime, so there is usually nothing to install. If NameTwin
shows an error about a missing WebView2 runtime, install the "Evergreen"
runtime from Microsoft and run NameTwin again.
