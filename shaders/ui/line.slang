// Anti-aliased line segments with round caps and optional dashes, one
// instanced quad per segment. Positions and widths are in physical pixels.

struct UBO
{
    float4x4 view_proj;
};
ParameterBlock<UBO> ubo;

struct VSInput
{
    uint vertexID : SV_VulkanVertexID;
    [[vk::location(0)]]
    float2 a : POS_A;
    [[vk::location(1)]]
    float2 b : POS_B;
    [[vk::location(2)]]
    float4 color : COLOR0;
    [[vk::location(3)]]
    float width : WIDTH;
    // Dash length, gap, and how far into the pattern `a` lies.
    [[vk::location(4)]]
    float3 dash : DASH;
};

struct VSOutput
{
    float4 position : SV_Position;
    // The pixel in the segment's frame: x along it from `a`, y across.
    float2 local : LOCAL;
    nointerpolation float4 color : COLOR0;
    // Segment length and half width.
    nointerpolation float2 shape : SHAPE;
    nointerpolation float3 dash : DASH;
};

// Room around the line for its anti-aliased edge.
static const float FRINGE = 1.0;

[shader("vertex")]
VSOutput vsmain(VSInput input)
{
    float2 uv = float2((input.vertexID << 1 & 2) >> 1, (input.vertexID & 2) >> 1);

    float2 d = input.b - input.a;
    float len = length(d);
    float2 dir = len > 0.0 ? d / len : float2(1.0, 0.0);
    float2 normal = float2(-dir.y, dir.x);
    float reach = input.width * 0.5 + FRINGE;

    float along = lerp(-reach, len + reach, uv.x);
    float across = lerp(-reach, reach, uv.y);
    float2 pos = input.a + dir * along + normal * across;

    VSOutput output;
    output.position = mul(ubo.view_proj, float4(pos, 1.0, 1.0));
    output.local = float2(along, across);
    output.color = input.color;
    output.shape = float2(len, input.width * 0.5);
    output.dash = input.dash;
    return output;
}

[shader("fragment")]
float4 fsmain(VSOutput input) : SV_Target
{
    float len = input.shape.x;
    float half_width = input.shape.y;

    // Distance to the segment, which rounds the caps.
    float nearest = clamp(input.local.x, 0.0, len);
    float dist = length(float2(input.local.x - nearest, input.local.y));
    float alpha = saturate(half_width + 0.5 - dist);

    float dash = input.dash.x;
    float gap = input.dash.y;
    if (dash > 0.0)
    {
        float period = dash + gap;
        float t = input.local.x + input.dash.z;
        t -= floor(t / period) * period;
        // Within a dash, with a pixel of soft edge at both of its ends.
        alpha *= saturate(min(t, dash - t) + 0.5);
    }

    if (alpha <= 0.0)
    {
        discard;
    }
    return float4(input.color.rgb, input.color.a * alpha);
}
