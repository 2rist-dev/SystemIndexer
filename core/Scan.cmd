@echo off
cd /d "%~dp0"
if not exist target\release\system-indexer.exe call Build.cmd
if not exist target\release\system-indexer.exe exit /b 1
target\release\system-indexer.exe scan "%~dp0system-%RANDOM%-%RANDOM%.sqlite"
pause
