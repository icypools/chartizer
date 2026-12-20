@echo off
rem Builds the ARM64 app in the Windows VM (scripts/validate-local.sh windows). From a Developer environment, so
rem rustc finds MSVC's link.exe (the VM's Visual Studio install is not listed by vswhere), with that link.exe ahead
rem of Git's own link (coreutils) on PATH, and Git's tools (find, dirname) ahead of Windows' FIND.
call "C:\Program Files (x86)\Microsoft Visual Studio\2022\BuildTools\Common7\Tools\VsDevCmd.bat" -arch=arm64 -host_arch=arm64 >nul || exit /b 1
set CHARTIZER_WINDOWS_PLATFORM=ARM64
"C:\Program Files\Git\usr\bin\bash.exe" -c "l=$(type -p link.exe); export PATH=\"${l%%/*}:/usr/bin:$PATH\"; ./build.sh windows"
