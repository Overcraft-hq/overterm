/// The 3D preview's shaders, compiled from here when the first model opens
/// (~50 ms, off the main thread): SwiftPM's command line builds no `.metal`
/// files. Vertices are fetched by number rather than handed over, so one
/// buffer of shared points draws flat triangles, their edges' lines and the
/// wireframe without another copy.
enum ModelShaders {
    static let source = """
        #include <metal_stdlib>
        using namespace metal;

        struct Frame {
            float4x4 projection;
            float4 eye;        // w: 1 in perspective, 0 straight on
            float4 back;       // w: the scene's radius
            float4 key;
            float4 fill;
            float4 ink;
            float4 view;       // width and height in pixels, a line's width, 1 for wireframe
            float4 grid;       // step, its height, how far it reaches, how strong
            float4 gridColor;
            float4 center;     // w: the darkest a surface is drawn
        };

        struct Item {
            float4x4 place;
            float4x4 turn;     // a normal's own transform
            float4 color;
            uint4 has;         // normals, a picture, a colour a point, a colour a triangle
        };

        struct Corner {
            float4 position [[position]];
            float3 world;
            float3 normal;
            float3 side;
            float2 uv;
            float4 color [[flat]];
            float4 tint;
        };

        static float3 linear(float3 c) { return select(pow((c + 0.055) / 1.055, 2.4), c / 12.92, c <= 0.04045); }
        static float4 unpack(uint c) { return unpack_unorm4x8_to_float(c); }

        vertex Corner surfaceVertex(uint id [[vertex_id]],
            constant Frame& frame [[buffer(0)]], constant Item& item [[buffer(1)]],
            device const packed_float3* points [[buffer(2)]], device const uint* corners [[buffer(3)]],
            device const packed_float3* normals [[buffer(4)]], device const packed_float2* uvs [[buffer(5)]],
            device const uint* pointColors [[buffer(6)]], device const uint* triangleColors [[buffer(7)]]) {
            uint triangle = id / 3;
            uint corner = id % 3;
            uint at = corners[id];
            float3 a = (item.place * float4(float3(points[corners[triangle * 3]]), 1)).xyz;
            float3 b = (item.place * float4(float3(points[corners[triangle * 3 + 1]]), 1)).xyz;
            float3 c = (item.place * float4(float3(points[corners[triangle * 3 + 2]]), 1)).xyz;
            Corner out;
            out.world = corner == 0 ? a : corner == 1 ? b : c;
            out.position = frame.projection * float4(out.world, 1);
            float3 flat = cross(b - a, c - a);
            out.normal = item.has.x ? (item.turn * float4(float3(normals[at]), 0)).xyz : flat;
            out.side = float3(corner == 0, corner == 1, corner == 2);
            out.uv = item.has.y ? float2(uvs[at]) : float2(0);
            out.color = item.color;
            out.tint = float4(1);
            if (item.has.z) out.tint = float4(linear(unpack(pointColors[at]).rgb), 1);
            if (item.has.w) {
                uint own = triangleColors[triangle];
                if (own != 0) { out.color = float4(linear(unpack(own).rgb), 1); out.tint = float4(1); }
            }
            return out;
        }

        fragment float4 surfaceFragment(Corner in [[stage_in]], constant Frame& frame [[buffer(0)]], constant Item& item [[buffer(1)]],
            texture2d<float> picture [[texture(0)]]) {
            constexpr sampler smooth(filter::linear, mip_filter::linear, address::repeat, max_anisotropy(8));
            float3 base = in.color.rgb * in.tint.rgb;
            if (item.has.y) base *= picture.sample(smooth, in.uv).rgb;
            // Black still has a shape.
            base += max(frame.center.w - dot(base, float3(0.21, 0.72, 0.07)), 0.0);
            float3 away = frame.eye.w > 0 ? normalize(frame.eye.xyz - in.world) : frame.back.xyz;
            float3 n = in.normal;
            float size = length(n);
            n = size > 0 ? n / size : away;
            // Files disagree on which side is out: whichever is looked at is lit.
            if (dot(n, away) < 0) n = -n;
            float sky = n.z * 0.5 + 0.5;
            float light = mix(0.20, 0.42, sky) + 0.72 * max(dot(n, frame.key.xyz), 0.0) + 0.16 * max(dot(n, frame.fill.xyz), 0.0);
            float shine = pow(max(dot(n, normalize(frame.key.xyz + away)), 0.0), 40.0) * 0.10;
            float3 lit = base * light + shine;
            if (frame.view.w > 0) {
                float3 wide = fwidth(in.side) * frame.view.z * 0.75;
                float3 near = smoothstep(float3(0), wide, in.side);
                float line = 1 - min3(near.x, near.y, near.z);
                return float4(mix(base, frame.ink.rgb, 0.5), line);
            }
            return float4(lit, 1);
        }

        struct Line {
            float4 position [[position]];
            float across;
        };

        vertex Line edgeVertex(uint id [[vertex_id]],
            constant Frame& frame [[buffer(0)]], constant Item& item [[buffer(1)]],
            device const packed_float3* points [[buffer(2)]], device const uint* ends [[buffer(3)]]) {
            uint line = id / 6;
            uint corner = id % 6;
            float3 from = (item.place * float4(float3(points[ends[line * 2]]), 1)).xyz;
            float3 to = (item.place * float4(float3(points[ends[line * 2 + 1]]), 1)).xyz;
            // A little nearer than the faces it lies between.
            if (frame.eye.w > 0) {
                from += (frame.eye.xyz - from) * 0.0015;
                to += (frame.eye.xyz - to) * 0.0015;
            } else {
                from += frame.back.xyz * frame.back.w * 0.003;
                to += frame.back.xyz * frame.back.w * 0.003;
            }
            float4 a = frame.projection * float4(from, 1);
            float4 b = frame.projection * float4(to, 1);
            // Cut at the near plane, where dividing would turn it round.
            if (a.z < 0 && b.z >= 0) a = mix(a, b, a.z / (a.z - b.z));
            else if (b.z < 0 && a.z >= 0) b = mix(b, a, b.z / (b.z - a.z));
            float2 along = (b.xy / b.w - a.xy / a.w) * frame.view.xy;
            float span = length(along);
            along = span > 1e-6 ? along / span : float2(1, 0);
            float2 out = float2(-along.y, along.x);
            // Two triangles: its start's two sides and its end's one, and the rest.
            bool end = corner == 2 || corner == 3 || corner == 5;
            float side = corner == 1 || corner == 4 || corner == 5 ? 1 : -1;
            float4 at = end ? b : a;
            float reach = frame.view.z * 0.5 + 0.5;
            at.xy += out * side * reach * 2 / frame.view.xy * at.w;
            Line result;
            result.position = a.z < 0 && b.z < 0 ? float4(0, 0, -1, 1) : at;
            result.across = side * reach;
            return result;
        }

        fragment float4 edgeFragment(Line in [[stage_in]], constant Frame& frame [[buffer(0)]], constant Item& item [[buffer(1)]]) {
            float cover = saturate(frame.view.z * 0.5 + 0.5 - abs(in.across));
            return float4(item.color.rgb, item.color.a * cover);
        }

        struct Ground {
            float4 position [[position]];
            float2 world;
        };

        vertex Ground gridVertex(uint id [[vertex_id]], constant Frame& frame [[buffer(0)]]) {
            float2 corner = float2(id == 1 || id == 2 || id == 4 ? 1 : -1, id == 2 || id == 4 || id == 5 ? 1 : -1);
            Ground out;
            out.world = frame.center.xy + corner * frame.grid.z;
            out.position = frame.projection * float4(out.world, frame.grid.y, 1);
            return out;
        }

        static float ruled(float2 at, float2 wide) {
            float2 off = abs(fract(at - 0.5) - 0.5) / max(wide, 1e-6);
            // Lines closer than their own width are a fog, not a grid.
            float2 thin = 1 - smoothstep(0.15, 0.5, wide);
            float2 line = (1 - saturate(off)) * thin;
            return max(line.x, line.y);
        }

        fragment float4 gridFragment(Ground in [[stage_in]], constant Frame& frame [[buffer(0)]]) {
            float2 at = in.world / frame.grid.x;
            float2 wide = fwidth(at);
            float line = max(ruled(at, wide) * 0.55, ruled(at / 10, wide / 10));
            float away = length(in.world - frame.center.xy) / frame.grid.z;
            return float4(frame.gridColor.rgb, frame.gridColor.a * line * (1 - smoothstep(0.25, 1.0, away)) * frame.grid.w);
        }
        """
}
