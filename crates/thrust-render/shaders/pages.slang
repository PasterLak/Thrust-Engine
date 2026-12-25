#ifndef THRUST_PAGES
#define THRUST_PAGES
#include "common.slang"

static const uint PAGED = 1u << 15;
static uint notedSheet = 0;
static float2 notedPlace;
static float notedWish;

float pagedLevel(uint slot, float2 uv, float level, float aspect, uint lot, bool noted) {
    PageBook* book = push.frame->pages;
    PageHead* head = &book->heads[slot];
    float2 reach = head->texel * (0.5 + 0.5 * aspect) * float(1u << head->levels >> 1);
    float wish = level + book->bias;
    float2 aside = float2((lot & 1) != 0 ? 1.0 : -1.0, (lot & 2) != 0 ? 1.0 : -1.0);
    notedSheet = noted ? slot : notedSheet;
    notedPlace = noted ? uv + reach * ((lot & 4) != 0 ? aside : 0.0) : notedPlace;
    notedWish = noted ? wish : notedWish;
    uint2 low = min(uint2(frac(uv - reach) * float2(head->grid)), head->grid - 1);
    uint2 high = min(uint2(frac(uv + reach) * float2(head->grid)), head->grid - 1);
    uint* rows = &book->floors[head->floors];
    uint2 lines = uint2(low.y, high.y) * head->grid.x;
    uint floor = max(max(rows[lines.x + low.x], rows[lines.x + high.x]), max(rows[lines.y + low.x], rows[lines.y + high.x]));
    return max(wish, float(floor));
}

void sendPage(Frame* frame, uint2 pixel) {
    PageHead* head = &frame->pages->heads[notedSheet];
    uint level = uint(max(notedWish, 0.0));
    if (level >= head->levels) return;
    uint2 grid = head->grid >> level;
    uint2 cell = min(uint2(frac(notedPlace) * float2(grid)), grid - 1);
    uint spot = (pixel.x * 73856093u) ^ (pixel.y * 19349663u) ^ (frame->index * 83492791u);
    spot ^= spot >> 15;
    frame->pages->asked[(spot * 2654435769u) >> 18] = head->first[level] + cell.y * grid.x + cell.x;
}

#endif
