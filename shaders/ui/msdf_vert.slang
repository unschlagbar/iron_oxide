
// 1. Uniform Buffer (Constant Buffer)
struct UBO
{
    float4x4 view_proj;
};
ParameterBlock<UBO> ubo;

[[vk::binding(0, 1)]]
Sampler2D texSampler;

struct VSInput
{
    uint vertexID : SV_VulkanVertexID;
    [[vk::location(0)]]
    float2 pos : POS;
    [[vk::location(1)]]
    float4 color : COLOR;
    [[vk::location(2)]]
    float2 uv_pos : UV_POS;
    [[vk::location(3)]]
    float px_range : PX_RANGE;
}

struct VSOutput
{
    float4 position : SV_Position;
    float2 uv : TEXCOORD;
    float4 color : COLOR;
    nointerpolation float pxRange : PX_RANGE;
};

float median(float r, float g, float b)
{
    return max(min(r, g), min(max(r, g), b));
}

[shader("vertex")]
VSOutput vsmain(VSInput input)
{
    VSOutput output;

    uint vertexID = input.vertexID % 6;
    float2 uv = float2((vertexID << 1 & 2) >> 1, (vertexID & 2) >> 1);
    output.position = mul(ubo.view_proj, float4(input.pos, 1.0, 1.0));

    output.uv = input.uv_pos;
    output.color = input.color;
    output.pxRange = input.px_range;

    return output;
}

[shader("fragment")]
float4 fsmain(VSOutput input) : SV_Target
{
    float3 msd = texSampler.SampleLevel(input.uv, 0).rgb;

    // msdfgen's reference: the edge is at 0.5, and the distance in screen
    // pixels gives a one pixel ramp across it. Below a range of one pixel
    // the far field would no longer reach zero.
    float sd = median(msd.r, msd.g, msd.b);
    float distance = max(input.pxRange, 1.0) * (sd - 0.5);
    float alpha = clamp(distance + 0.5, 0.0, 1.0);

    return float4(input.color.rgb, input.color.a * alpha);
}
