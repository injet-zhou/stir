// Two premultiplied composition surfaces from the same samples. The second
// target masks the compositor's backdrop. Desktop pixels never enter this shader.
cbuffer Frame : register(b0) {
    float2 size;           // monitor DIP
    float2 texel;          // DIP per raster pixel
    float time;
    float amount;
    float style;
    uint n;
    float4 bounds;         // footprint of the stroke, padded by the brush radius
    float4 stroke[40];     // x, y, age in seconds, first point flag
};

float4 vs(uint i : SV_VertexID) : SV_Position {
    return float4((i == 1) ? 3 : -1, (i == 2) ? -3 : 1, 0, 1);
}
struct Layers { float4 color : SV_Target0; float4 blur : SV_Target1; };

float hash(float2 p) {
    float3 q = frac(p.xyx * float3(.1031,.1030,.0973));
    q += dot(q, q.yzx + 33.33);
    return frac((q.x + q.y) * q.z);
}
float noise(float2 x) {
    float2 cell = floor(x);
    float2 t = frac(x);
    t = t*t*(3.-2.*t);
    return lerp(lerp(hash(cell),hash(cell+float2(1,0)),t.x),
                lerp(hash(cell+float2(0,1)),hash(cell+1.),t.x), t.y);
}

// Signed highlights and contact shadows around a spherical cap.
float3 cap(float2 v, float aa) {
    float d = length(v);
    float glass = 1.-smoothstep(1.-aa,1.+aa,d);
    float shade = exp2(-9.*abs(d-.9))*saturate(.6-v.y*.8);
    float rim = exp2(-10.*abs(d-.81))*saturate(.35+v.y*.85);
    float2 h = (v+float2(.29,.44))*float2(.82,1.23);
    float spec = exp2(-29.*dot(h,h));
    float shadow = saturate(1.-abs(length(v-float2(.13,.24))-1.)*2.6);
    return float3(glass, saturate(rim*.86 + spec*1.3), shade*.56 + shadow*.25);
}
float3 beads(float2 p, float pitch, float seed) {
    float2 cell = floor(p/pitch);
    float h = hash(cell+seed);
    float2 jitter = float2(hash(cell+3.71),hash(cell+1.51))-.5;
    float2 xy = (frac(p/pitch)-.5-.51*jitter)*pitch;
    float r = .55 + pitch*(.027+.14*h*h*h);
    xy.y /= .99+.24*h;
    return cap(xy/r, min(.9,texel.x/r)) * smoothstep(.13,.39,h);
}

float wiped(float2 p) {
    float k = 0.;
    [loop] for(uint i=0; i<n; ++i) {
        float2 a = stroke[i].xy;
        float2 b = stroke[max(1u,i)-1].xy;
        float2 ab = (b-a)*(1.-stroke[i].w);
        float2 ap = p-a;
        float2 v = ap - ab*saturate(dot(ap,ab)/max(1.,dot(ab,ab)));
        float age = stroke[i].z;
        float r = 54. - min(24.,age*1.5);
        k = max(k,(1.-smoothstep(.35*r*r,r*r,dot(v,v)))*(1.-smoothstep(1.,16.,age)));
    }
    return k;
}
Layers ps(float4 position : SV_Position) {
    Layers o = (Layers)0;
    float2 p = position.xy*texel;
    float2 v = abs(p/size*2.-1.);
    // Fourth-order radial norm follows a wide monitor while rounding the corners.
    float radius = sqrt(sqrt(dot(v*v,v*v)));
    if (radius < .51 || amount < .001) return o;
    float breath = .5-.5*cos(time*.69);
    float cloud = noise(p*.011)*.56 + noise(p*.027)*.29 + noise(p*.092)*.15;
    float grain = hash(floor(p/texel))-.5;
    float front = lerp(.947,.56,amount) + (style>1.5 ? .052*(.5-breath) : 0.);
    float mist = smoothstep(front,1.075,radius + .092*(cloud-.47));
    float reach = saturate(amount*2.35);
    float m = mist * reach * (.73+.27*cloud);
    if (m < .001) return o;
    float wipe = 0.;
    [branch] if (n > 0 && all(p >= bounds.xy) && all(p <= bounds.zw)) {
        wipe = wiped(p);
    }
    m *= 1.-.993*wipe;
    float3 tint = float3(.82,.913,.94);
    float a = .21+.27*amount+.075*grain+.18*(cloud-.5);
    float blur = .72;
    float3 bead = 0.;
    if (style < .5) {
        bead = beads(p, 36., 2.57)*.83 + beads(p+7.,12.,.73)*.56;
        // The motion is local to a single droplet. A wet wake lingers, then seals.
        float cycle = floor(time/29.);
        float t = time-cycle*29.;
        float side = hash(cycle.xx);
        float x = 19.+hash(cycle.xx+.1)*33.;
        if (side > .5) x=size.x-x;
        float y0 = size.y*(.09+.52*hash(cycle.xx+.7));
        float y = y0+min(2.4,t)*min(2.4,t)*44.;
        float2 delta = float2(p.x-x-sin((p.y-y0)*.076)*1.2, p.y-y);
        float trail = (1.-smoothstep(1.,5.,abs(delta.x))) * smoothstep(y0,y0+10.,p.y)
                    * (1.-smoothstep(y-6.,y,p.y))*(1.-smoothstep(2.5,12.,t));
        float fade = smoothstep(0.,.3,t)*(1.-smoothstep(2.4,6.,t));
        bead = lerp(bead,0.,trail*.74) + cap(delta/float2(5.,7.8),.18)*fade;
        blur *= 1.-.63*trail;
        a *= 1.-.56*trail;
    } else if (style < 1.5) {
        float2 ice = mul(float2x2(.866,-.5,.5,.866),p);
        float2 skew = mul(float2x2(.866,.5,-.5,.866),p);
        float frost = noise(ice*float2(.042,.78))*noise(ice*float2(.028,.09));
        float spurs = noise(skew*float2(.04,.72))*noise(skew*float2(.05,.1));
        float crystal = pow(saturate(max(frost,spurs)+.075),2.7) + .16*grain;
        tint=float3(.835,.89,.972)+.11*crystal;
        a += .035+.62*crystal;
        blur=.84;
    } else {
        tint=lerp(float3(.78,.9,.87),float3(1.,.918,.804),breath*.74);
        a = .17+.15*amount+.08*breath+.02*grain;
        blur=.46+.21*breath;
    }
    a = saturate(a) * (1.-.61*saturate(bead.x));
    blur *= 1.-saturate(bead.x);
    float shadow=saturate(bead.z)*.76;
    float glint=saturate(bead.y)*.94;
    float4 c = float4(tint*a,a);
    c = lerp(c,float4(.084,.19,.236,1.),shadow);
    c = lerp(c,1.,glint);
    o.color = c*m;
    o.blur = (m*blur).xxxx;
    return o;
}
