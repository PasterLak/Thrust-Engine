struct MeshOut {
    float4 position : SV_Position;
    float2 uv;
    float3 world;
    float3 normal;
    nointerpolation float2 origin;
    nointerpolation float still;
};

struct DepthOut {
    float4 position : SV_Position;
    float2 uv;
};
