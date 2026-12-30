#ifndef THRUST_QUIET
#define THRUST_QUIET
#include "common.slang"

[vk::constant_id(6)] const bool QUIET = false;

bool hasBackdrop(Frame* frame) {
    return !QUIET && frame->backdrop != NO_TEXTURE;
}

bool hasOwnAir(Frame* frame) {
    return !STUDIO && !QUIET && frame->studioExposure > 0.0;
}

#endif
