// Everything a window has, painted by one program. Each quad is six cells of
// four numbers, and says by itself what it is: gpu.rs writes them. The
// arithmetic is the one of draw.rs, so that both paint the same.
//
// OpenGL puts its version and VERTEX or FRAGMENT before this; for Vulkan it is
// compiled beforehand (tools/shaders.sh).

#ifdef VULKAN
#extension GL_EXT_samplerless_texture_functions : require
layout(set = 0, binding = 0, std430) readonly buffer Cells { uvec4 cells[]; };
layout(set = 1, binding = 0) uniform texture2D masks;
layout(set = 1, binding = 1) uniform texture2D pictures;
layout(push_constant) uniform Frame { vec2 size; int extra; };
#define PASS(n) layout(location = n)
#define VERTEX_NUMBER gl_VertexIndex
uvec4 cell(int i) { return cells[i]; }
#else
precision highp float;
precision highp int;
uniform highp usampler2D cells;
uniform highp sampler2D masks;
uniform highp sampler2D pictures;
uniform vec2 size;
uniform int extra;
#define PASS(n)
#define VERTEX_NUMBER gl_VertexID
uvec4 cell(int i) { return texelFetch(cells, ivec2(i & 1023, i >> 10), 0); }
#endif

#ifdef VERTEX
PASS(0) flat out int quad;

void main() {
    int n = VERTEX_NUMBER;
    quad = n / 6 * 6;
    int corner = n % 6;
    ivec4 r = ivec4(cell(quad));
    bool right = corner == 1 || corner == 2 || corner == 4;
    bool low = corner == 2 || corner == 4 || corner == 5;
    vec2 at = vec2(right ? r.z : r.x, low ? r.w : r.y);
    gl_Position = vec4(at / size * 2.0 - 1.0, 0.0, 1.0);
}
#endif

#ifdef FRAGMENT
PASS(0) flat in int quad;
layout(location = 0) out vec4 result;

// 0xAARRGGBB, already multiplied by its alpha.
vec4 color(uint c) {
    return vec4((c >> 16) & 255u, (c >> 8) & 255u, c & 255u, c >> 24) / 255.0;
}

// How much of a pixel is inside of one end of a line of a shape.
float inside(vec2 corner, int x) {
    float across = corner.x - (float(x) + 0.5);
    if (across <= 0.0) return 1.0;
    return clamp(corner.x + 0.5 - length(vec2(across, corner.y)), 0.0, 1.0);
}

// Of a rectangle with rounded corners.
float coverage(ivec4 a, vec4 r, ivec2 at) {
    if (at.x < a.x || at.y < a.y || at.x >= a.z || at.y >= a.w) return 0.0;
    float above = float(at.y - a.y) + 0.5;
    float below = float(a.w - at.y) - 0.5;
    vec2 left = above < r.x ? vec2(r.x, r.x - above) : below < r.w ? vec2(r.w, r.w - below) : vec2(0.0);
    vec2 right = above < r.y ? vec2(r.y, r.y - above) : below < r.z ? vec2(r.z, r.z - below) : vec2(0.0);
    float c = min(inside(left, at.x - a.x), inside(right, a.z - 1 - at.x));
    return floor(c * 255.0 + 0.5) / 255.0;
}

vec4 paint(uvec4 p, ivec2 at) {
    if (p.x == 0u) return color(p.y);
    int g = extra + int(p.y);
    vec4 way = uintBitsToFloat(cell(g));
    vec2 v = vec2(at);
    float t = p.x == 1u ? way.x + v.x * way.y + v.y * way.z : length(v - way.xy) / way.z;
    int i = int(clamp(t, 0.0, 1.0) * float(int(p.z) - 1) + 0.5);
    return color(cell(g + 1 + (i >> 2))[i & 3]);
}

void main() {
    ivec2 at = ivec2(gl_FragCoord.xy);
    uvec4 head = cell(quad + 1);
    ivec4 a = ivec4(cell(quad + 2));
    uvec4 b = cell(quad + 3);
    uvec4 d = cell(quad + 4);
    uint kind = head.x & 255u;
    vec4 c;
    if (kind == 3u) {
        // A picture: the pixel of it that is under the middle of this one.
        ivec2 from = at - a.xy;
        ivec2 all = ivec2(b.zw);
        int pace = int(d.x);
        int x = min((from.x * pace + pace / 2) >> 16, all.x - 1);
        int y = clamp((from.y * 2 + 1) * all.y / (2 * max(a.w - a.y, 1)), 0, all.y - 1);
        vec4 t = texelFetch(pictures, ivec2(b.xy) + ivec2(x, y), 0);
        if ((head.x & 256u) != 0u) c = color(d.y) * t.a;
        else if ((head.x & 512u) != 0u) c = t * (float(head.w) / 255.0);
        else c = vec4(t.rgb * t.a, t.a) * (float(head.w) / 255.0);
    } else {
        c = paint(cell(quad + 5), at);
        if (kind == 1u) {
            vec4 r = uintBitsToFloat(b);
            int border = int(d.x);
            if (border > 0) {
                vec4 line = color(d.y);
                vec4 edge = line + c * (1.0 - line.a);
                ivec4 rest = a + ivec4(border, border, -border, -border);
                c = mix(edge, c, coverage(rest, max(r - float(border), 0.0), at));
            }
            c *= coverage(a, r, at);
        } else if (kind == 2u) {
            c *= texelFetch(masks, at - a.xy + ivec2(b.xy), 0).r;
        }
    }
    float left = 1.0;
    for (int i = 0; i < int(head.z); i++) {
        int clip = extra + int(head.y) + i * 2;
        left = min(left, coverage(ivec4(cell(clip)), uintBitsToFloat(cell(clip + 1)), at));
    }
    result = c * left;
}
#endif
