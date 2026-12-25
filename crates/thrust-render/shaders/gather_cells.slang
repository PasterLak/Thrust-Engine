#ifndef THRUST_GATHER_CELLS
#define THRUST_GATHER_CELLS
#include "common.slang"

int2 gatherOffset(Frame* frame) {
    uint turn = frame->index & 3;
    return int2(int(turn & 1), int((turn & 1) ^ (turn >> 1)));
}

int2 gatherPixel(Frame* frame, int2 cell) {
    return min(cell * 2 + gatherOffset(frame), int2(frame->size) - 1);
}

#endif
