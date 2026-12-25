struct Kind {
    vec4 color;
    vec4 last;
    vec4 motion;
    vec4 shape;
    vec4 air;
};

BLOCK(Kinds) {
    Kind kinds[32];
    vec4 clock;
    vec4 moved[8];
} NAMED(swarm);
