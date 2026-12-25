// The window's own outline, for a window the compositor draws no frame around:
// a hairline along its edge and rounded corners. Two draws over the finished
// frame, each one triangle that covers the window and each with its own blend.

struct Outline
{
    float4 color;
    // All in window pixels.
    float2 size;
    float radius;
    float thickness;
};
[[vk::push_constant]]
ConstantBuffer<Outline> outline;

struct VSOutput
{
    float4 position : SV_Position;
};

[shader("vertex")]
VSOutput vsmain(uint id : SV_VulkanVertexID)
{
    VSOutput output;
    float2 uv = float2((id << 1) & 2, id & 2);
    output.position = float4(uv * 2.0 - 1.0, 0.0, 1.0);
    return output;
}

// How far outside the rounded window a pixel is; negative inside.
float distance_to_edge(float2 pixel)
{
    float2 middle = outline.size * 0.5;
    float2 q = abs(pixel - middle) - middle + outline.radius;
    return length(max(q, 0.0)) + min(max(q.x, q.y), 0.0) - outline.radius;
}

// Blended over the frame like anything else.
[shader("fragment")]
float4 fsborder(VSOutput input) : SV_Target
{
    float coverage = saturate(distance_to_edge(input.position.xy) + outline.thickness + 0.5);
    return float4(outline.color.rgb, outline.color.a * coverage);
}

// Blended so that the colour is multiplied by this and the alpha replaced: the
// ui's own blending leaves the alpha under a soft edge below one, and the
// compositor takes premultiplied colour.
[shader("fragment")]
float4 fsmask(VSOutput input) : SV_Target
{
    return float4(0.0, 0.0, 0.0, saturate(0.5 - distance_to_edge(input.position.xy)));
}
