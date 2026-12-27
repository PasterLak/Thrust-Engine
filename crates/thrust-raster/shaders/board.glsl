vec4 shadeBoard(vec2 corner, float opacity) {
    vec2 right = dFdx(corner) * 0.25;
    vec2 up = dFdy(corner) * 0.25;
    vec4 sum = vec4(0.0);
    for (int i = 0; i < 4; i++) {
        vec2 turn = vec2(i < 2 ? 1.0 : -1.0, (i & 1) == 0 ? 0.5 : -0.5);
        vec2 spot = i < 2 ? turn : turn.yx * vec2(1.0, -1.0);
        vec4 part = overlayTexel(corner + right * spot.x + up * spot.y);
        sum += vec4(part.rgb * part.a, part.a);
    }
    vec4 color = vec4(sum.rgb / max(sum.a, 1e-4), sum.a * 0.25 * opacity);
    if (frame.passing.x > 0.0) {
        vec3 light = pow(color.rgb, vec3(2.2)) * 0.9;
        color.rgb = sqrt(light / (1.0 + light));
    }
    return color;
}
