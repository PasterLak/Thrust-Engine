struct Push {
    uint* cells;
    uint width;
};
[[vk::push_constant]] ConstantBuffer<Push> push;
[[vk::constant_id(0)]] const uint ADDED = 0;

[shader("raygeneration")]
void main() {
    uint2 id = DispatchRaysIndex().xy;
    push.cells[id.y * push.width + id.x] = id.y * 1000 + id.x + ADDED;
}
