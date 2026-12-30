@echo off
setlocal
call "C:\Program Files (x86)\Microsoft Visual Studio\2022\BuildTools\VC\Auxiliary\Build\vcvars64.bat" >nul 2>nul || exit /b 1
cd /d "%~dp0"
if not exist obj mkdir obj
if not exist check mkdir check
set S=.
set FLAGS=/nologo /std:c++17 /O2 /MT /EHsc /W4 /WX /utf-8 /wd4191 /DNDEBUG /DWIN32_LEAN_AND_MEAN /DNOMINMAX /I%S%\sdk /I%S%\src
cl %FLAGS% /MP4 /c /Fo:obj\ %S%\src\runtime.cpp %S%\src\asi.cpp %S%\src\profiles.cpp %S%\src\compat.cpp %S%\src\title.cpp %S%\src\dll.cpp || exit /b 1
set RT=obj\runtime.obj obj\asi.obj obj\profiles.obj obj\compat.obj
link /nologo /DLL /OUT:TOJIHook.dll /IMPLIB:obj\TOJIHook.lib obj\dll.obj obj\title.obj %RT% || exit /b 1
cl %FLAGS% /Fo:obj\ /Fe:check\profiles_test.exe %S%\tests\profiles_test.cpp /link obj\title.obj %RT% || exit /b 1
cl %FLAGS% /Fo:obj\ /Fe:check\image_test.exe %S%\tests\image_test.cpp /link obj\title.obj %RT% || exit /b 1
cl %FLAGS% /DBBC_CLOSE_TEST /Fo:obj\ /Fe:check\close_test.exe %S%\src\frame_close.cpp || exit /b 1
cl %FLAGS% /Fo:obj\ /Fe:check\idle_test.exe tests\idle_test.cpp /link obj\title.obj %RT% || exit /b 1
cl %FLAGS% /Fo:obj\ /Fe:check\script_test.exe tests\script_test.cpp /link obj\asi.obj obj\profiles.obj obj\compat.obj obj\title.obj || exit /b 1
echo OK
