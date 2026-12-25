layout(location = 0) in vec4 birth;
layout(location = 1) in vec4 thrown;
layout(location = 2) in vec4 lit;
layout(location = 3) in vec4 sort;

struct Kind {
    vec4 color;
    vec4 last;
    vec4 motion;
    vec4 shape;
    vec4 air;
};

layout(std140) uniform Kinds {
    Kind kinds[32];
    vec4 clock;
    vec4 moved[8];
};

out vec2 corner;
out vec3 glowing;
out vec3 lighted;
out float opacity;
flat out int form;

void main() {
    Kind kind = kinds[int(sort.x)];
    float age = clock.w - birth.w;
    float life = thrown.w;
    float drag = kind.air.x;
    float pull = kind.motion.z;
    float impact = kind.motion.w;
    vec3 last = clock.xyz * kind.air.y - vec3(0.0, pull / drag, 0.0);
    float time = clamp(age, 0.0, min(life, sort.z));
    float slowed = exp(-drag * time);
    vec3 back = moved[int(sort.w)].xyz;
    vec3 place = birth.xyz - back + last * time + (thrown.xyz - last) * ((1.0 - slowed) / drag);
    vec3 speed = last + (thrown.xyz - last) * slowed;
    bool shown = age >= 0.0 && age < life;
    bool resting = false;
    if (age > sort.z) {
        shown = shown && impact >= 0.0;
        resting = true;
        place.y = lit.w - back.y + 0.004;
        time = age - sort.z;
        for (int i = 0; i < 4 && resting; i++) {
            speed = vec3(speed.x * 0.7, -speed.y, speed.z * 0.7) * max(impact, 0.0);
            if (length(speed) < 0.25) break;
            float flight = 2.0 * speed.y / max(pull, 0.001);
            float passed = min(time, flight);
            place += speed * passed - vec3(0.0, 0.5 * pull * passed * passed, 0.0);
            speed.y -= pull * passed;
            resting = time >= flight;
            time -= flight;
        }
        if (resting) speed = vec3(0.0);
    }
    float seed = sort.y;
    vec3 away = place - frame.eye;
    float ahead = dot(away, frame.forward);
    shown = shown && ahead > 0.08;
    float share = clamp(age / life, 0.0, 1.0);
    float radius = mix(kind.color.w, kind.last.w, share) * (0.35 + 0.3 * seed);
    float wide = max(radius, ahead * frame.tanY / frame.size.y * 1.2);
    float cover = radius / max(wide, 1e-6);
    vec3 view = away / max(length(away), 1e-4);
    vec3 along = vec3(0.0);
    float tail = 0.0;
    if (kind.shape.x > 0.0) {
        vec3 swept = speed * kind.shape.x;
        swept -= view * dot(swept, view);
        tail = length(swept) * 0.5;
        if (tail > 1e-5) along = swept / (tail * 2.0);
    }
    float turning = resting ? 0.0 : age * kind.shape.y;
    vec3 side;
    if (tail > 1e-5) {
        side = normalize(cross(along, view));
    } else {
        float turn = seed * 6.2831853 + turning * (seed - 0.5) * 2.0;
        along = frame.up * cos(turn) + frame.right * sin(turn);
        side = frame.right * cos(turn) - frame.up * sin(turn);
        cover *= cover;
    }
    form = int(kind.shape.w);
    if (form == 2) side *= 0.55 + 0.45 * abs(sin(seed * 40.0 + turning));
    float strength = cover * clamp((1.0 - share) / kind.shape.z, 0.0, 1.0) * clamp((ahead - 0.08) / (wide * 2.0 + 0.02), 0.0, 1.0);
    corner = vec2(float(gl_VertexID & 1), float(gl_VertexID >> 1)) * 2.0 - 1.0;
    vec3 tint = mix(kind.color.rgb, kind.last.rgb, share);
    glowing = tint * kind.motion.x;
    lighted = tint * lit.rgb;
    opacity = kind.motion.y * strength;
    glowing *= strength;
    vec3 world = place - along * tail + side * (corner.x * wide) + along * (corner.y * (tail + wide));
    gl_Position = shown ? frame.viewProjection * vec4(world, 1.0) : vec4(0.0, 0.0, 2.0, 1.0);
}
