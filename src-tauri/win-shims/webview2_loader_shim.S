# MSVC C++ runtime compatibility shims for WebView2LoaderStatic.lib when it is
# linked by MinGW-w64.  The static library contains C++ code built with MSVC,
# so its operator new/delete and std::nothrow references use MSVC mangled names.
# These tiny thunks forward allocation to the MinGW C runtime; the second
# parameter of the nothrow overload is unused.

# Must live in .tls$ZZZ: the MinGW CRT marks the 8-byte `_tls_start` header in
# plain .tls, and the PE TLS block copied for every thread is the range
# `_tls_start.._tls_end`.  A plain .tls input from this archive is placed before
# `_tls_start` (our archive precedes libmingw32), which would shift every Rust
# `#[thread_local]` variable relative to its SECREL relocation and corrupt
# thread-locals (e.g. tokio's CONTEXT).  .tls$ZZZ is emitted after `_tls_start`
# and before libmingw32's own `.tls$ZZZ` marker `_tls_end`, so the symbol lands
# inside the real TLS block.
.section .tls$ZZZ,"dw"
.globl _Init_thread_epoch
_Init_thread_epoch:
    .long -2

.text
.globl "??2@YAPEAX_KAEBUnothrow_t@std@@@Z"
"??2@YAPEAX_KAEBUnothrow_t@std@@@Z":
    jmp malloc

.globl "??_U@YAPEAX_K@Z"
"??_U@YAPEAX_K@Z":
    jmp malloc

.globl "??3@YAXPEAX_K@Z"
"??3@YAXPEAX_K@Z":
    jmp free

.globl "??_V@YAXPEAX@Z"
"??_V@YAXPEAX@Z":
    jmp free

.data
.globl "?nothrow@std@@3Unothrow_t@1@B"
"?nothrow@std@@3Unothrow_t@1@B":
    .byte 0
