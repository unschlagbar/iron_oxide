// Filled triangles of the overlay, one colour per vertex.
struct UBO
{
    float4x4 view_proj;
};
ParameterBlock<UBO> ubo;

struct VSInput
{
    [[vk::location(0)]]
    float2 pos : POS;
    [[vk::location(1)]]
    float4 color : COLOR;
}

struct VSOutput
{
    float4 position : SV_Position;
    float4 color : COLOR;
};

[shader("vertex")]
VSOutput vsmain(VSInput input)
{
    VSOutput output;
    output.position = mul(ubo.view_proj, float4(input.pos, 1.0, 1.0));
    output.color = input.color;
    return output;
}

[shader("fragment")]
float4 fsmain(VSOutput input) : SV_Target
{
    return input.color;
}
