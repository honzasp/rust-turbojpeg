#include <turbojpeg.h>

// Since TurboJPEG 3.2, `tj3Init()` is a macro that calls `tj3InitVersion()`, so bindgen cannot see
// it. The library still exports the function, so we declare it here.
#ifdef tj3Init
#undef tj3Init
DLLEXPORT tjhandle tj3Init(int initType);
#endif
