
// 1. Uniform Buffer (Constant Buffer)
struct UBO
{
    float4x4 view_proj;
};
ParameterBlock<UBO> ubo;

// 2. Strukturen für Datenaustausch
struct VSInput
{
    uint vertexID : SV_VulkanVertexID;
    [[vk::location(0)]]
    float4 color : COLOR0;
    [[vk::location(1)]]
    float4 borderColor : COLOR1;
    [[vk::location(2)]]
    uint4 border : BORDER; // left, top, right, bottom
    [[vk::location(3)]]
    int x : POS_X;
    [[vk::location(4)]]
    int y : POS_Y;
    [[vk::location(5)]]
    int width : WIDTH;
    [[vk::location(6)]]
    int height : HEIGHT;
    [[vk::location(7)]]
    uint corner : CORNER;
};

struct VSOutput
{
    float4 position : SV_Position;
    float2 uv : TEXCOORD0;
    // The flat inputs packed: colour, border colour, border widths (a byte each)
    // and corner radius; fewer values to hand each pixel makes it cheaper.
    nointerpolation uint4 packed : PACKED;
    nointerpolation float2 size : SIZE;
};

uint pack(float4 c)
{
    uint4 b = uint4(round(saturate(c) * 255.0));
    return b.x | (b.y << 8) | (b.z << 16) | (b.w << 24);
}

float4 unpack(uint v)
{
    return float4(v & 0xff, (v >> 8) & 0xff, (v >> 16) & 0xff, v >> 24) / 255.0;
}

[shader("vertex")]
VSOutput vsmain(VSInput input)
{
    VSOutput output;

    float2 uv = float2((input.vertexID << 1 & 2) >> 1, (input.vertexID & 2) >> 1);

    float2 size = float2(input.width, input.height);
    float2 pos = float2(input.x, input.y) + size * uv;
    output.position = mul(ubo.view_proj, float4(pos, 1.0, 1.0));

    output.uv = uv * size;
    output.size = size;
    uint4 b = min(input.border, 255);
    output.packed = uint4(
        pack(input.color),
        pack(input.borderColor),
        b.x | (b.y << 8) | (b.z << 16) | (b.w << 24),
        input.corner);

    return output;
}

[shader("fragment")]
float4 fsmain(VSOutput input) : SV_Target
{
    const float AA = 0.85;
    const float INV_AA = 1.0 / AA;
    const float EPS = 0.001;

    float4 color = unpack(input.packed.x);
    float4 border = float4(input.packed.z & 0xff, (input.packed.z >> 8) & 0xff,
        (input.packed.z >> 16) & 0xff, input.packed.z >> 24);
    float corner = float(input.packed.w);
    float width = input.size.x;
    float height = input.size.y;
    float2 uv = input.uv;

    float maxBorder = max(max(border.x, border.y), max(border.z, border.w));

    // Most pixels lie clear of every border and corner: plain fill.
    float2 edge = min(uv, input.size - uv);
    if (min(edge.x, edge.y) >= max(maxBorder, corner))
        return color;

    bool hasBorder = maxBorder > EPS;
    float4 borderColor = unpack(input.packed.y);
    float4 outColor;

    // STRAIGHT BORDER
    if (hasBorder)
    {
        float4 onBorderMask = float4(
            step(uv.x, border.x),
            step(width - border.z, uv.x),
            step(uv.y, border.y),
            step(height - border.w, uv.y));
        float onStraightBorder = step(EPS, dot(onBorderMask, float4(1.0)));
        outColor = lerp(color, borderColor, onStraightBorder);
    }
    else
    {
        outColor = color;
    }

    // CORNERS
    if (corner < 1.0)
        return outColor;

    float2 cornerDist = min(uv, float2(width, height) - uv);
    if (cornerDist.x >= corner || cornerDist.y >= corner)
        return outColor;

    float4 inCornerMask = float4(
        step(uv.y, corner) * step(uv.x, corner),
        step(uv.y, corner) * step(width - corner, uv.x),
        step(height - corner, uv.y) * step(width - corner, uv.x),
        step(height - corner, uv.y) * step(uv.x, corner));

    float4 cornerX = float4(corner, width - corner, width - corner, corner);
    float4 cornerY = float4(corner, corner, height - corner, height - corner);
    float2 cornerCenter = float2(dot(cornerX, inCornerMask), dot(cornerY, inCornerMask));

    float2 d = uv - cornerCenter;
    float dist2 = dot(d, d);
    float outerR2 = corner * corner;

    if (dist2 > outerR2)
        discard;

    float dist = sqrt(dist2);
    float outerAA = clamp((corner - dist) * INV_AA, 0.0, 1.0);

    if (hasBorder)
    {
        float4 borderWidths = float4(
            max(border.x, border.y),
            max(border.z, border.y),
            max(border.z, border.w),
            max(border.x, border.w));
        float borderWidth = dot(borderWidths, inCornerMask);
        float borderMix = clamp((corner - dist - borderWidth) * INV_AA, 0.0, 1.0);
        outColor = lerp(borderColor, color, borderMix);
    }

    outColor.a *= outerAA;
    return outColor;
}
