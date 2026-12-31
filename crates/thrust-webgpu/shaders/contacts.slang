#include "dialect.slang"
#include "source.slang"
#include "occlusion.glsl"

[shader("fragment")]
float4 contactsFragment(ScreenOut input) : SV_Target {
    pixel = vec2(input.position.x, call.rows[0].w - input.position.y);
    return findContacts();
}

[shader("fragment")]
float4 smoothFragment(ScreenOut input) : SV_Target {
    pixel = vec2(input.position.x, call.rows[0].w - input.position.y);
    return smoothContacts();
}
