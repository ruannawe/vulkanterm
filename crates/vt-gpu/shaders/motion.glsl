// Adapted from Metalterm shaders/keypress.h, uitext.metal and decay.metal.
// Copyright (c) 2026 Alex Shumihin. MIT, see ../../vt-app/METALTERM-LICENSE.
// Codes 1..9 match KEYS. Codes 11..17 are ERASE + 10.
float sat(float x) { return clamp(x,0.,1.); }
float curve(vec4 c, float t) {
    float u = t;
    for (int i=0; i<4; ++i) {
        float v=1.-u;
        float x=3.*u*v*(v*c.x+u*c.z)+u*u*u;
        float dx=3.*(v*v*c.x+2.*u*v*(c.z-c.x)+u*u*(1.-c.z));
        u=sat(u-(x-t)/max(dx,1e-6));
    }
    return 3.*u*(1.-u)*((1.-u)*c.y+u*c.w)+u*u*u;
}
void animate(uint mode, uint piece, float t, vec2 cell, vec2 size,
             inout vec2 pos, inout vec2 tex, inout vec4 ink) {
    const vec4 ease=vec4(.2,.85,.25,1.);
    const vec3 warm=vec3(1.,.8157,.6353);
    const vec3 accent=vec3(1.,.706,.431);
    float p=1.-t;
    vec2 scale=vec2(1.);
    vec2 anchor=vec2(.5);
    vec2 delta=vec2(0.);
    float a=1.;
    // For erase variants cell.x is the fixed-point display scale.
    float dpi=cell.x/256.;
    if (mode==1u) a=t;
    else if (mode==2u || mode==4u) {
        a=curve(ease,t);
        delta=(1.-a)*(mode==2u ? vec2(0.,cell.y*5./24.) : vec2(cell.x,0.));
    } else if (mode==3u) {
        a=mix(.35,1.,sat(t*2.));
        scale=vec2(mix(1.4,1.,curve(vec4(.3,1.3,.5,1.),t)));
    } else if (mode==5u) {
        ink.rgb=mix(warm,ink.rgb,smoothstep(.2,1.,t));
    } else if (mode==6u) {
        scale=vec2(2.3-1.3*p*p);
        a=.85*p*p;
        ink.rgb=warm;
    } else if (mode==7u) {
        a=sat(t*3.);
        delta.y=(7.*(curve(vec4(.3,1.2,.5,1.),t)-1.)+sin(sat(t/.72)*3.141593)*p)*cell.y/24.;
    } else if (mode==8u) a=mix(.1,1.,curve(ease,t));
    else if (mode==9u) {
        float f=curve(ease,t);
        scale.x=mix(.12,1.,f);
        anchor.x=0.;
        a=.5+.5*f;
    } else if (mode==11u) {
        scale=1.-vec2(.95*sat((t-.48)/.52),.93*sat(t/.62));
        a=1.-.3*t;
    } else if (mode==12u) {
        scale=vec2(1.)+vec2(-.96,.2)*(1.-p*p*p);
        anchor.x=0.;
        a=1.-t*t;
        ink.rgb=mix(ink.rgb,accent,sat(t*1.6));
    } else if (mode==13u) {
        float k=float(piece);
        float q=1.-sat((t-k*.13)/(1.-k*.13));
        delta.x=-(1.-q*q)*7.*dpi*(1.-k*.24);
        a=q;
        if (piece!=0u) { a*=.30; ink.rgb=accent; }
    } else if (mode==14u) {
        a=p*p;
        delta.y=-t*1.2*dpi;
        ink.rgb=mix(ink.rgb,accent,t);
    } else if (mode==15u || mode==17u) {
        float band=float(piece);
        float count=mode==15u ? 6. : 7.;
        float h=size.y/count;
        tex.y=pos.y=band*h+pos.y/count;
        if (mode==15u) {
            float seed=fract(band*.31+.43);
            float q=sat((t-seed*.22)/(1.-seed*.22));
            delta=vec2((piece%2u==0u?-1.:1.)*q*q*(11.+seed*14.),(band-3.)*q*.5)*dpi;
            a=(1.-q)*(1.-q);
            ink.rgb=mix(ink.rgb,vec3(.49),q*.7);
        } else {
            float q=sat((t-band/count*.42)/.56);
            delta=vec2(sin(t*.42/.19+band*1.7)*q*1.3,-q*q*10.)*dpi;
            a=pow(1.-q,1.6);
            ink.rgb=mix(ink.rgb,accent,q*.5);
        }
    } else if (mode==16u) {
        scale=vec2(1.-.5*t*t);
        a=p*(1.-.4*t);
        ink.rgb=mix(ink.rgb,vec3(.49),t);
    }
    pos=pos*scale+size*anchor*(1.-scale)+delta;
    ink.a*=a;
}
