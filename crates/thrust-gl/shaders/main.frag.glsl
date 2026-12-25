#if defined(SKY) || defined(COPY) || defined(OVERLAY) || defined(BOARD)
in vec2 corner;
uniform vec3 texel;
#elif defined(SPECK)
in vec2 corner;
in vec3 glowing;
in vec3 lighted;
in float opacity;
flat in int form;
#elif defined(GROUND)
in vec3 worldPosition;
in vec3 worldNormal;
in vec4 soil;
#else
in vec2 surfaceUv;
in vec3 worldPosition;
in vec3 worldNormal;
flat in vec2 origin;
#endif
#ifndef DEPTH_ONLY
out vec4 picture;
#endif
#ifdef PAINT
uniform vec4 paint[4];
#endif

void main() {
#if defined(SKY)
    picture = shadeSky(corner);
#elif defined(COPY)
    picture = copyPicture(corner * 0.5 + 0.5, texel.xy, texel.z);
#elif defined(OVERLAY)
    picture = overlayTexel(corner * 0.5 + 0.5);
#elif defined(BOARD)
    picture = shadeBoard(corner, texel.x);
#elif defined(SPECK)
    picture = shadeSpeck(corner, glowing, lighted, opacity, form);
#elif defined(PAINT)
    picture = shadePaint(paint[0], paint[1], paint[2], paint[3].x, worldPosition, worldNormal, origin);
#elif defined(GROUND)
    picture = shadeGround(worldPosition, worldNormal, soil);
#elif defined(TINT)
    picture = shadeTint(worldPosition, worldNormal);
#elif defined(CLEAR)
    picture = shadeGlass(worldPosition, worldNormal);
#elif defined(VEILS)
    picture = shadeVeil(surfaceUv, worldPosition, worldNormal);
#elif defined(WATER)
    picture = shadeWater(surfaceUv, worldPosition);
#elif defined(DEPTH_ONLY)
    if (CUTOUT) cutHoles(surfaceUv);
#else
    picture = shadeSurface(surfaceUv, worldPosition, worldNormal, origin);
#endif
}
