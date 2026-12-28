vec4 splatPicture(vec2 corner, vec4 tone) {
    float away = dot(corner, corner);
    if (away > 8.0) discard;
    float cover = tone.a * exp(-0.5 * away);
    return vec4(tone.rgb * cover, cover);
}
