// What the window shows (src/render/screen.rs): the engine's picture, and its interface over it.
//
//   dxc -T vs_6_6 -E corner -Fo screen_corner.dxil screen.hlsl
//   dxc -T ps_6_6 -E texel -Fo screen_texel.dxil screen.hlsl
//   dxc -T ps_6_6 -E pane -Fo screen_pane.dxil screen.hlsl
//
// The interface has a size of its own, and its colours are multiplied by how much they cover. On a screen in HDR the engine makes its picture for
// that (PQ, BT.2020), but not its interface: that is brought there, its white as bright as `white` says (nits).
cbuffer C : register(b0) {
    uint under, over, what;
    float white;
    float2 size;
};
SamplerState stretch : register(s0);

static const uint COVERED = 1, UNDER_IS_PLAIN = 2, OVER_IS_PLAIN = 4, UNDER_IS_PQ = 8, OVER_IS_PQ = 16;

float4 corner(uint i : SV_VertexID) : SV_Position {
    return float4(float2(i & 1, i >> 1) * 4.0 - 1.0, 0.0, 1.0);
}

float3 pq(float3 nits) {
    float3 p = pow(saturate(nits / 10000.0), 0.1593017578125);
    return pow((0.8359375 + 18.8515625 * p) / (1.0 + 18.6875 * p), 78.84375);
}

float4 brought(float4 c, float white) {
    float covers = saturate(c.a);
    float3 l = pow(saturate(c.rgb / max(covers, 1e-4)), 2.2);
    float3 wide = float3(
        dot(l, float3(0.6274039, 0.3292830, 0.0433131)),
        dot(l, float3(0.0690973, 0.9195404, 0.0113623)),
        dot(l, float3(0.0163914, 0.0880133, 0.8955953)));
    return float4(pq(wide * white) * covers, covers);
}

// The title can keep sending PQ after the display changes. As in dimmed(), clip above SDR white.
float4 ordinary(float4 c) {
    float covers = saturate(c.a);
    float3 p = pow(saturate(c.rgb / max(covers, 1e-4)), 1.0 / 78.84375);
    float3 nits = 10000.0 * pow(max(p - 0.8359375, 0.0) / (18.8515625 - 18.6875 * p), 1.0 / 0.1593017578125);
    float3 narrow = float3(
        dot(nits, float3(1.6604910, -0.5876411, -0.0728499)),
        dot(nits, float3(-0.1245505, 1.1328999, -0.0083494)),
        dot(nits, float3(-0.0181508, -0.1005789, 1.1187297)));
    return float4(pow(saturate(narrow / 150.0), 1.0 / 2.2) * covers, covers);
}

float4 texel(float4 at : SV_Position) : SV_Target {
    Texture2D<float4> picture = ResourceDescriptorHeap[under];
    float4 c = float4(picture.Load(int3(at.xy, 0)).rgb, 1.0);
    if (what & UNDER_IS_PLAIN)
        c = brought(c, white);
    if (what & UNDER_IS_PQ)
        c = ordinary(c);
    if (what & COVERED) {
        Texture2D<float4> laid = ResourceDescriptorHeap[over];
        float4 i = laid.SampleLevel(stretch, at.xy / size, 0.0);
        if (what & OVER_IS_PLAIN)
            i = brought(i, white);
        if (what & OVER_IS_PQ)
            i = ordinary(i);
        c.rgb = c.rgb * (1.0 - i.a) + i.rgb;
    }
    return float4(c.rgb, 1.0);
}

// A panel of ours over it, texel for texel: from where it begins on, row by row, blue in the lowest byte.
//
// This runs for pixels beside the panel as well: they are drawn four at a time, and at its edge some of the four lie outside. Nobody sees what
// comes of them, but they read too, and the card does not know how long the buffer is.
cbuffer P : register(b0) {
    uint2 begins, extent;
    float nits;
};
ByteAddressBuffer sheet : register(t0);

float4 pane(float4 at : SV_Position) : SV_Target {
    uint2 p = min(uint2(at.xy) - begins, extent - 1);
    uint c = sheet.Load(4 * (p.y * extent.x + p.x));
    float4 t = float4(c >> 16 & 255, c >> 8 & 255, c & 255, c >> 24) / 255.0;
    return nits > 0.0 ? brought(t, nits) : t;
}
