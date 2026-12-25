// Scales a part of a limited-range BT.709 NV12 picture, either to the same format
// or to full-range RGB. On the way it can be turned, colored and darkened.

Texture2D<float> luma_plane : register(t0);
Texture2D<float2> chroma_plane : register(t1);
SamplerState linear_clamp : register(s0);

cbuffer Layout : register(b0) {
    // The part of the turned source that is drawn, in its coordinates.
    float2 origin;
    float2 size;
    // The size of an output pixel, in the same coordinates.
    float2 pixel;
    // Samples per output pixel in each direction, so that no detail of a much
    // larger source is skipped.
    uint samples;
    // Chroma samples sit on the left pixel of each pair, in the output and in the
    // source. These keep them there.
    float target_shift;
    // Multiplied with (x, y, 1), they find a turned position in the source.
    float3 across;
    float source_shift;
    float3 down;
    // 0 is black, 1 changes nothing.
    float light;
    // The exponent of the brightness, and the factors of contrast, saturation
    // and warmth.
    float4 colors;
};

static const float BLACK = 16.0 / 255.0;
static const float GRAY = 128.0 / 255.0;
static const float LUMA_RANGE = 219.0 / 255.0;
static const float CHROMA_RANGE = 224.0 / 255.0;

float2 sample_position(Corner corner, float2 spread, uint row, uint column) {
    float2 offset = (float2(column, row) + 0.5) / samples - 0.5;
    return origin + corner.uv * size + offset * spread;
}

bool is_outside(float2 position) {
    return any(position < 0) || any(position > 1);
}

float2 in_source(float2 position) {
    float3 place = float3(position, 1);
    return float2(dot(across, place), dot(down, place));
}

bool keeps_colors() {
    return all(colors == float4(1, 1, 1, 0));
}

// From 0 to 1, before it is darkened.
float colored_luma(float2 position) {
    float y = (luma_plane.SampleLevel(linear_clamp, in_source(position), 0) - BLACK) / LUMA_RANGE;
    return keeps_colors() ? y : saturate((pow(saturate(y), colors.x) - 0.5) * colors.y + 0.5);
}

float luma(Corner corner) : SV_Target {
    float sum = 0;
    for (uint row = 0; row < samples; row++) {
        for (uint column = 0; column < samples; column++) {
            float2 position = sample_position(corner, pixel, row, column);
            sum += is_outside(position) ? 0 : colored_luma(position);
        }
    }
    return BLACK + sum / (samples * samples) * light * LUMA_RANGE;
}

float2 colored_chroma(float2 position, float from) {
    float2 place = in_source(position) + float2(from, 0);
    float2 uv = chroma_plane.SampleLevel(linear_clamp, place, 0) - GRAY;
    if (keeps_colors()) {
        return uv;
    }
    // Black stays black, however warm the picture becomes.
    float warmth = colors.w * colored_luma(position) * CHROMA_RANGE;
    return uv * colors.y * colors.z + float2(-warmth, warmth);
}

// `to` and `from` are the shifts in the output and in the source.
float2 average_chroma(Corner corner, float2 spread, float to, float from) {
    float2 sum = 0;
    for (uint row = 0; row < samples; row++) {
        for (uint column = 0; column < samples; column++) {
            float2 position = sample_position(corner, spread, row, column);
            sum += is_outside(position) ? 0 : colored_chroma(position + float2(to, 0), from);
        }
    }
    return GRAY + sum / (samples * samples) * light;
}

// This plane has half the size, so its pixels are twice as large.
float2 chroma(Corner corner) : SV_Target {
    return average_chroma(corner, 2 * pixel, target_shift, source_shift);
}

float4 rgb(Corner corner) : SV_Target {
    float y = (luma(corner) - BLACK) / LUMA_RANGE;
    float2 uv = (average_chroma(corner, pixel, 0, 0) - GRAY) / CHROMA_RANGE;
    return float4(saturate(float3(y + 1.5748 * uv.y,
                                  y - 0.187324 * uv.x - 0.468124 * uv.y,
                                  y + 1.8556 * uv.x)), 1);
}
