// Tiles of clear liquid glass. Those that come close flow into one another like drops.
Texture2D behind : register(t0);
Texture2D words : register(t1);
SamplerState smp : register(s0);
cbuffer Panel : register(b0) {
    float2 size; float scale; float count;
    float4 finger;    // where it is, how strong its light is, how far drops reach for each other
    float4 tiles[16]; // middle and half size, in pixels
    float4 more[16];  // radius, how white, how much of its words is to be seen
    float4 rest[16];  // middle and half size where the words were painted
    float4 sheet;     // how large that was
};

float4 vs(uint i : SV_VertexID) : SV_Position {
    float2 p = float2((i << 1) & 2, i & 2);
    return float4(p * float2(2, -2) + float2(-1, 1), 0, 1);
}

// Distance to the edge of a tile: negative inside. Corners that are not half circles flow into the sides.
float edge(float2 p, float4 c, float r) {
    float2 q = abs(p - c.xy) - c.zw + r;
    float2 o = max(q, 0);
    float e = r < min(c.z, c.w) - 0.5 ? 2.35 : 2;
    return pow(pow(o.x, e) + pow(o.y, e), 1 / e) + min(max(q.x, q.y), 0) - r;
}
// Distance to all of them. Within `finger.w` two surfaces melt together.
float all(float2 p, out int who) {
    float d = 1e6, near = 1e6;
    who = 0;
    for (int i = 0; i < (int)count; i++) {
        float e = edge(p, tiles[i], more[i].x);
        if (e < near) { near = e; who = i; }
        if (finger.w > 0.5) {
            float h = saturate(0.5 + 0.5 * (d - e) / finger.w);
            d = lerp(d, e, h) - finger.w * h * (1 - h);
        } else d = min(d, e);
    }
    return d;
}
float all(float2 p) { int w; return all(p, w); }

static const float2 TAPS[12] = {
    float2(-0.326, -0.406), float2(-0.840, -0.074), float2(-0.696, 0.457), float2(-0.203, 0.621), float2(0.962, -0.195), float2(0.473, -0.480),
    float2(0.519, 0.767), float2(0.185, -0.893), float2(0.507, 0.064), float2(0.896, 0.412), float2(-0.322, -0.933), float2(-0.792, -0.598)
};

float4 ps(float4 pos : SV_Position) : SV_Target {
    float2 p = pos.xy;
    int who;
    float d = all(p, who);
    float4 c = tiles[who], m = more[who], w0 = rest[who];
    float reach = 16 * scale;
    if (d > reach) return 0;
    float inside = saturate(0.5 - d);
    float k = 1 - saturate(max(d, 0) / reach);
    float shadow = 0.035 * k * k;
    if (inside <= 0) return float4(0, 0, 0, shadow);

    float2 n = float2(all(p + float2(1, 0)) - all(p - float2(1, 0)), all(p + float2(0, 1)) - all(p - float2(0, 1)));
    n /= max(length(n), 1e-4);

    // The edge is a quarter of a circle: steep outside, flat further in.
    float bevel = max(min(17 * scale, c.w * 0.6), 1);
    float t = saturate(-d / bevel);
    float steep = 1 - sqrt(saturate(1 - (1 - t) * (1 - t)));
    float2 at = p - n * steep * bevel * 1.5;
    float soft = smoothstep(0, 1, t);
    float lod = log2(max(scale, 1)) + lerp(0.5, 2.2, soft), wide = lerp(1.5, 9, soft) * scale;
    float2 fringe = n * steep * bevel * 0.06;
    float3 g = 0;
    for (int j = 0; j < 12; j++) {
        float2 q = at + TAPS[j] * wide;
        g.r += behind.SampleLevel(smp, (q + fringe) / size, lod).r;
        g.g += behind.SampleLevel(smp, q / size, lod).g;
        g.b += behind.SampleLevel(smp, (q - fringe) / size, lod).b;
    }
    g /= 12;
    // Measured: colours come out stronger, everything else stays as it is.
    float3 LUMA = float3(0.2126, 0.7152, 0.0722);
    float l = dot(g, LUMA);
    g = saturate((l + (g - l) * 1.4) * 0.95 + 0.03);
    // A breath of sea water.
    g = lerp(g, float3(0.50, 0.78, 0.82), 0.07);
    // White words need something darker than a white page under them.
    g *= lerp(1, 0.62, smoothstep(0.62, 0.95, dot(g, LUMA)));
    // Light spreads in the glass from where it is touched.
    float2 f0 = (p - finger.xy) / (78 * scale);
    float touch = finger.z * exp(-dot(f0, f0));
    g += touch * 0.24;

    // Light meets the rim from the upper left and leaves it at the lower right.
    float f = abs(dot(n, float2(-0.7071, -0.7071)));
    float b = (d + 1.0 * scale) / (1.0 * scale);
    float rim = exp(-b * b) * (0.13 + 0.33 * pow(f, 1.4) + touch * 0.35);
    // Partly a white line, partly more light.
    g = saturate(lerp(g, 1, saturate(rim)) + rim * 0.22);
    g = lerp(g, 1, m.y * m.z * m.z);

    // The words ride on the glass and stretch with it.
    float2 at0 = w0.xy + (p - c.xy) * w0.zw / max(c.zw, 1);
    float4 w = words.SampleLevel(smp, at0 / sheet.xy, 0) * m.z;
    // White that is not solid adds its light instead of covering what is behind it.
    float cover = w.a - min(w.r, min(w.g, w.b)) < 0.01 ? w.a * w.a : w.a;
    g = saturate(w.rgb + g * (1 - cover));
    return float4(g * inside, inside + (1 - inside) * shadow);
}
