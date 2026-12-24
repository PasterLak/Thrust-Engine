void cutHoles(vec2 surfaceUv) {
    if (albedoTexel(surfaceUv * surface.uvScale).a < 0.5) discard;
}
