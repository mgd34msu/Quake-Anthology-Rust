// SPDX-License-Identifier: GPL-2.0-or-later
//! Oracle observations from `bun /tmp/shader_parse_golden.ts` against the
//! real shader parser in the TS tree.

#![allow(dead_code)]

pub const OBS: &[(&str, &str)] = &[
    (
        "basic",
        "name=shader\nstages=1\nimage:textures/basic|one/zero|less-equal+w|none|identitylighting|identity|texture||-|1/0/0/256/0\nparms=\ncull=front\nsort=null\nsky=null\nfog=null\nsun=null\ndeforms=\npoly=false,nomip=false,nopic=false,merge=false,range=0,clamp=0\nwarn=\ndir=",
    ),
    (
        "blend",
        "name=shader\nstages=1\nimage:textures/a|src-alpha/one-minus-src-alpha|less-equal|none|wave(sin/0.5/0.25/0/1)|portal(100)|texture||-|8/8/0/101/0\nparms=\ncull=front\nsort=null\nsky=null\nfog=null\nsun=null\ndeforms=\npoly=false,nomip=false,nopic=false,merge=false,range=100,clamp=0\nwarn=\ndir=",
    ),
    (
        "lightmap",
        "name=shader\nstages=1\nimage:textures/b|one/one|equal|gt0|identitylighting|identity|vector(1,0,0,0,1,0)|scale:2,3,scroll:0.5,0.25,rotate:90|-|1/0/6/268566562/0\nparms=\ncull=front\nsort=null\nsky=null\nfog=null\nsun=null\ndeforms=\npoly=false,nomip=false,nopic=false,merge=false,range=0,clamp=0\nwarn=\ndir=",
    ),
    (
        "multi",
        "name=shader\nstages=5\nanimation:textures/f1,textures/f2,textures/f3@5|one/zero|less-equal+w|none|identitylighting|identity|texture||-|1/0/0/256/0;image:textures/c:clamp|one/zero|less-equal+w|none|identitylighting|identity|texture||-|1/0/0/256/0;whiteimage|one/zero|less-equal+w|none|identitylighting|identity|texture||-|1/0/0/256/0;lightmap|one/zero|less-equal+w|none|identitylighting|identity|lightmap||-|1/0/0/256/1;video:textures/movie|one/zero|less-equal+w|none|identitylighting|identity|texture||-|1/0/0/256/0\nparms=trans\ncull=none\nsort=10\nsky=null\nfog=null\nsun=null\ndeforms=autosprite2{\"kind\":\"autosprite2\"}\npoly=false,nomip=false,nopic=false,merge=false,range=0,clamp=0\nwarn=\ndir=",
    ),
    (
        "skyfog",
        "name=shader\nstages=1\nimage:textures/sky|one/zero|less-equal+w|none|identitylighting|identity|texture||-|1/0/0/256/0\nparms=\ncull=front\nsort=null\nsky={\"outerBox\":\"env/outer\",\"cloudHeight\":256,\"innerBox\":\"env/inner\"}\nfog={\"color\":{\"x\":0.10000000149011612,\"y\":0.20000000298023224,\"z\":0.30000001192092896},\"depthForOpaque\":1000}\nsun={\"color\":{\"x\":1,\"y\":0.8999999761581421,\"z\":0.800000011920929},\"intensity\":1.2000000476837158,\"azimuth\":135,\"elevation\":-30}\ndeforms=wave{\"kind\":\"wave\",\"spread\":0.009999999776482582,\"wave\":{\"kind\":\"sin\",\"base\":0,\"amplitude\":2,\"phase\":0,\"frequency\":3}};move{\"kind\":\"move\",\"direction\":{\"x\":0,\"y\":0,\"z\":1},\"wave\":{\"kind\":\"sin\",\"base\":0,\"amplitude\":1,\"phase\":0,\"frequency\":1}};normal{\"kind\":\"normal\",\"amplitude\":5,\"frequency\":2}\npoly=false,nomip=false,nopic=false,merge=false,range=0,clamp=0\nwarn=\ndir=",
    ),
    (
        "bulgetext",
        "name=shader\nstages=1\nimage:textures/sky|one/zero|less-equal+w|none|identitylighting|identity|texture||-|1/0/0/256/0\nparms=\ncull=front\nsort=null\nsky=null\nfog=null\nsun=null\ndeforms=bulge{\"kind\":\"bulge\",\"width\":10,\"height\":20,\"speed\":30};text{\"kind\":\"text\",\"index\":3};autosprite{\"kind\":\"autosprite\"}\npoly=false,nomip=false,nopic=false,merge=false,range=0,clamp=0\nwarn=\ndir=",
    ),
    (
        "fifthdeform",
        "ShaderParseError:<shader>:6:22: WARNING: unknown general shader parameter '10' in 'shader'\n",
    ),
    ("unknown", "ShaderParseError:<shader>:5:1: WARNING: unknown parameter 'bogus' in shader 'bad'\n"),
    ("inspect", "bad:rejected,good:accepted"),
    (
        "empty",
        "ShaderParseError:<shader>:3:1: Shader has no stages and is neither sky nor fog; source uses an implicit material",
    ),
    ("noclose", "ShaderParseError:<shader>:4:5: WARNING: no matching '}' found\n"),
    ("tcmod5", "ShaderParseError:<shader>:9:1: A stage cannot exceed four tcMod directives"),
    (
        "warns",
        "name=shader\nstages=1\nimage:textures/x|one/one|less-equal|none|identitylighting|const(0.5)|texture|none|-|1/9/0/34/0\nparms=\ncull=front\nsort=null\nsky=null\nfog=null\nsun=null\ndeforms=\npoly=false,nomip=false,nopic=false,merge=false,range=0,clamp=0\nwarn=WARNING: missing parm for blendFunc in shader 'shader';WARNING: unknown blend mode 'bogus' in shader 'shader', substituting GL_ONE;WARNING: unknown blend mode 'one' in shader 'shader', substituting GL_ONE;WARNING: unknown rgbGen parameter 'bogus' in shader 'shader';WARNING: unknown texgen parm in shader 'shader';WARNING: unknown tcMod 'bogus' in shader 'shader'\ndir=",
    ),
    (
        "alphaconst",
        "ShaderParseError:<shader>:5:16: alphaGen const reaches undefined source byte conversion",
    ),
    ("missing", "ShaderParseError:<shader>:4:1: WARNING: missing parameter for 'map' keyword in shader 'm'\n"),
    (
        "directives",
        "name=shader\nstages=1\nimage:textures/d|one/zero|less-equal+w|none|identitylighting|identity|texture||-|1/0/0/256/0\nparms=\ncull=front\nsort=null\nsky=null\nfog=null\nsun=null\ndeforms=\npoly=true,nomip=true,nopic=true,merge=true,range=0,clamp=2.5\nwarn=\ndir=qer_editorimage(textures/d);q3map_nolightmap();tesssize(100);light(3)",
    ),
];
