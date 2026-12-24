void cutHoles(vec2 surfaceUv) {
    if ((surface.flags & SHELL) != 0u) discard;
    if (albedoTexel(surfaceUv * surface.uvScale).a < 0.5) discard;
}
