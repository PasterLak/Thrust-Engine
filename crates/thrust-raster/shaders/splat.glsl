HELD const float REACH = 2.8284271;
HELD const float SOFTEST = 0.15;
HELD const float WIDEST = 1024.0;

vec2 parts(uint both) {
    return max(vec2(ivec2(int(both << 16), int(both)) >> 16) / 32767.0, -1.0);
}

struct Blob {
    vec4 place;
    vec2 corner;
    vec4 tone;
};

Blob splatBlob(int chosen, int number, mat4 board, vec2 look) {
    ivec2 size = splatSize();
    int first = chosen * 2;
    ivec2 spot = ivec2(first % size.x, first / size.x);
    uvec4 head = splatTexel(spot);
    uvec4 tail = splatTexel(spot + ivec2(1, 0));
    vec4 color = vec4((uvec4(head.w) >> uvec4(0u, 8u, 16u, 24u)) & 255u) / 255.0;
    vec3 place = (board * vec4(uintBitsToFloat(head.xyz), 1.0)).xyz;
    vec2 one = parts(tail.x);
    vec2 two = parts(tail.y);
    vec2 three = parts(tail.z);
    mat3 spread = mat3(vec3(one, two.x), vec3(one.y, two.y, three.x), vec3(two.x, three))
        * uintBitsToFloat(tail.w);
    mat3 turn = transpose(mat3(vec3(frame.right), vec3(frame.up), vec3(frame.forward)));
    vec3 seen = turn * (place - frame.eye);
    vec4 center = frame.viewProjection * vec4(place, 1.0);
    vec2 corner = vec2(float(number & 1), float(number >> 1)) * 2.0 - 1.0;
    Blob blob;
    blob.corner = corner;
    blob.tone = vec4(0.0);
    blob.place = vec4(0.0, 0.0, 2.0, 1.0);
    if (seen.z < 0.05 || max(abs(center.x), abs(center.y)) > center.w * 1.5) return blob;
    vec2 focal = 0.5 * frame.size / (vec2(frame.tanX, frame.tanY) * seen.z);
    vec3 across = vec3(focal.x, 0.0, -focal.x * seen.x / seen.z);
    vec3 upward = vec3(0.0, focal.y, -focal.y * seen.y / seen.z);
    mat3 whole = turn * mat3(board[0].xyz, board[1].xyz, board[2].xyz);
    spread = whole * spread * transpose(whole);
    vec3 flattened = spread * across;
    float xx = dot(across, flattened);
    float xy = dot(upward, flattened);
    float yy = dot(upward, spread * upward);
    float before = max(xx * yy - xy * xy, 0.0);
    xx += SOFTEST;
    yy += SOFTEST;
    float after = xx * yy - xy * xy;
    float middle = 0.5 * (xx + yy);
    float away = length(vec2(0.5 * (xx - yy), xy));
    float longest = middle + away;
    float shortest = max(middle - away, SOFTEST);
    vec2 way = abs(xy) > 1e-6 * longest ? normalize(vec2(xy, longest - xx)) : (xx >= yy ? vec2(1.0, 0.0) : vec2(0.0, 1.0));
    vec2 sides = min(sqrt(vec2(longest, shortest)) * REACH, WIDEST);
    vec2 shift = way * corner.x * sides.x + vec2(-way.y, way.x) * corner.y * sides.y;
    blob.corner = corner * REACH;
    color.a *= look.x * clamp(sqrt(before / max(after, 1e-12)) * 1.5, 0.0, 1.0);
    if (color.a < 0.002) return blob;
    vec3 shown = color.rgb;
    if (look.y != 1.0) shown *= pow(look.y, 1.0 / 2.2);
    if (frame.passing.x > 0.0) {
        vec3 light = pow(shown, vec3(2.2)) * 0.9;
        shown = sqrt(light / (1.0 + light));
    }
    blob.tone = vec4(shown, color.a);
    center.xy += shift * 2.0 / frame.size * center.w;
    blob.place = center;
    return blob;
}
