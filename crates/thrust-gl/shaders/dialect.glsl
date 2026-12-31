#define BLOCK(name) layout(std140) uniform name
#define NAMED(name) name
#define PACKED vec3
#define HELD
#define saturate(value) clamp(value, 0.0, 1.0)
#define pixel gl_FragCoord.xy
#define frontFacing gl_FrontFacing
