// Minimal MSVC CRT compatibility shims required to link Microsoft's
// WebView2LoaderStatic.lib using MinGW-w64 (x86_64-pc-windows-gnu).
//
// webview2-com-sys only links the static loader on MSVC; on GNU targets it
// normally links WebView2Loader.dll.  The build script redirects that link to
// WebView2LoaderStatic.lib and compiles this shim (plus the small assembly file
// next to it) to satisfy the handful of MSVC runtime symbols the static
// library expects.  With the linker script in build.rs the produced Windows
// executable no longer imports WebView2Loader.dll, so it ships as a single exe.

#include <windows.h>
#include <stdint.h>

/* MSVC /GS stack cookie (the static loader was compiled with /GS). */
uintptr_t __security_cookie = 0x00002B992DDFA232ULL;

void __security_check_cookie(uintptr_t cookie) {
    if (cookie != __security_cookie) {
        __fastfail(2 /* FAST_FAIL_STACK_COOKIE_CHECK_FAILURE */);
    }
}

/*
 * MSVC thread-safe function-local static initialization.
 *
 * The MSVC-generated code in WebView2LoaderStatic.lib checks
 *
 *     if (guard > _Init_thread_epoch)  -> call _Init_thread_header(guard)
 *     if (guard == -1)                 -> this thread won, run initializer
 *                                        then call _Init_thread_footer(guard)
 *
 * Guards start at 0, become -1 while initializing and finally -2 once
 * initialized.  _Init_thread_epoch is a native COFF .tls variable defined in
 * webview2_loader_shim.S and stays -2, so 0 > -2 enters the slow path on the
 * first call and -2 > -2 does not on subsequent calls.  A second thread that
 * sees -1 waits on the condition variable until the initializer publishes -2.
 */
static SRWLOCK init_lock = SRWLOCK_INIT;
static CONDITION_VARIABLE init_cv = CONDITION_VARIABLE_INIT;

void _Init_thread_header(volatile int* pOnce) {
    AcquireSRWLockExclusive(&init_lock);
    while (*pOnce == -1) {
        SleepConditionVariableSRW(&init_cv, &init_lock, INFINITE, 0);
    }
    if (*pOnce == 0) {
        *pOnce = -1;
    }
    ReleaseSRWLockExclusive(&init_lock);
}

void _Init_thread_footer(volatile int* pOnce) {
    AcquireSRWLockExclusive(&init_lock);
    *pOnce = -2;
    WakeAllConditionVariable(&init_cv);
    ReleaseSRWLockExclusive(&init_lock);
}
