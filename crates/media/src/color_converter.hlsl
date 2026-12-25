// Converts full-range RGB to limited-range BT.709 NV12, scaling if needed.

Texture2D<float4> source : register(t0);
SamplerState linear_clamp : register(s0);

cbuffer Layout : register(b0) {
    // Half the width of an output pixel, in source coordinates.
    float half_pixel;
    float3 unused;
};

float luma(Corner corner) : SV_Target {
    float3 rgb = source.Sample(linear_clamp, corner.uv).rgb;
    return dot(rgb, float3(0.182586, 0.614231, 0.062007)) + 16.0 / 255.0;
}

// Chroma samples sit on the left pixel of each pair, as players expect. Two
// samples on that pixel's edges average it with both of its neighbors.
float2 chroma(Corner corner) : SV_Target {
    float2 left = float2(corner.uv.x - 2 * half_pixel, corner.uv.y);
    float3 rgb = 0.5 * (source.Sample(linear_clamp, left).rgb
                      + source.Sample(linear_clamp, corner.uv).rgb);
    return float2(dot(rgb, float3(-0.100644, -0.338572, 0.439216)),
                  dot(rgb, float3(0.439216, -0.398942, -0.040274))) + 128.0 / 255.0;
}
