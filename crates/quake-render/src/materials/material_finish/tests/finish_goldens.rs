// SPDX-License-Identifier: GPL-2.0-or-later
#![allow(dead_code)]

pub const OBS: &[&str] = &[
    "plain|sort:3:lm:-1:haslm:false:unfog:1:kind:generic:env:none:fogpass:equal:diag:|stages:st0:act:true:tmu:0:bits:256:rgb:1:a:identity:tc:3:lm:false:fog:none:blend:one/zero:map:image",
    "two|sort:3:lm:-1:haslm:false:unfog:2:kind:generic:env:none:fogpass:equal:diag:|stages:st0:act:true:tmu:0:bits:256:rgb:1:a:identity:tc:3:lm:false:fog:none:blend:one/zero:map:image ;; st1:act:true:tmu:1:bits:34:rgb:1:a:identity:tc:3:lm:false:fog:none:blend:one/one:map:image",
    "missing|sort:3:lm:-1:haslm:false:unfog:1:kind:generic:env:none:fogpass:equal:diag:missing-image:0|stages:st0:act:false:tmu:null:bits:256:rgb:1:a:identity:tc:0:lm:false:fog:none:blend:one/zero:map:image",
    "sky|sort:2:lm:-1:haslm:false:unfog:1:kind:sky:env:none:fogpass:equal:diag:|stages:st0:act:true:tmu:0:bits:256:rgb:1:a:identity:tc:3:lm:false:fog:none:blend:one/zero:map:image",
    "lmcleared|sort:3:lm:-1:haslm:false:unfog:1:kind:generic:env:none:fogpass:equal:diag:lightmap-cleared:null|stages:st0:act:true:tmu:0:bits:256:rgb:1:a:identity:tc:3:lm:false:fog:none:blend:one/zero:map:image",
    "twostage-lm|sort:3:lm:5:haslm:true:unfog:2:kind:generic:env:none:fogpass:equal:diag:|stages:st0:act:true:tmu:0:bits:256:rgb:1:a:identity:tc:3:lm:false:fog:none:blend:one/zero:map:image ;; st1:act:true:tmu:0:bits:19:rgb:2:a:identity:tc:2:lm:true:fog:none:blend:dst-color/zero:map:lightmap",
    "detail-off|sort:3:lm:-1:haslm:false:unfog:2:kind:generic:env:none:fogpass:equal:diag:|stages:st0:act:true:tmu:0:bits:256:rgb:1:a:identity:tc:3:lm:false:fog:none:blend:one/zero:map:image ;; st1:act:true:tmu:1:bits:34:rgb:1:a:identity:tc:3:lm:false:fog:none:blend:one/one:map:image",
    "detail-on|sort:3:lm:-1:haslm:false:unfog:2:kind:generic:env:none:fogpass:equal:diag:|stages:st0:act:true:tmu:0:bits:256:rgb:1:a:identity:tc:3:lm:false:fog:none:blend:one/zero:map:image ;; st1:act:true:tmu:1:bits:34:rgb:1:a:identity:tc:3:lm:false:fog:none:blend:one/one:map:image",
    "vcol|sort:3:lm:-1:haslm:false:unfog:1:kind:generic:env:none:fogpass:equal:diag:|stages:st0:act:true:tmu:0:bits:256:rgb:9:a:skip:tc:3:lm:false:fog:none:blend:one/zero:map:image",
    "vcol3|sort:3:lm:-1:haslm:false:unfog:1:kind:generic:env:none:fogpass:equal:diag:|stages:st0:act:true:tmu:0:bits:256:rgb:1:a:identity:tc:3:lm:false:fog:none:blend:one/zero:map:image",
    "vcol3lm|sort:3:lm:-1:haslm:false:unfog:1:kind:generic:env:none:fogpass:equal:diag:lightmap-cleared:null|stages:st0:act:true:tmu:0:bits:256:rgb:1:a:identity:tc:3:lm:false:fog:none:blend:one/zero:map:image",
    "err-lmidx|RangeError:FinishShader lightmapIndex must be a source lightmap sentinel or non-negative int32",
    "err-count|RangeError:FinishShader needs exactly one image result for each parsed stage",
    "imp-default|sort:3:lm:-1:haslm:false:unfog:1:kind:generic:env:none:fogpass:equal:diag:|stages:st0:act:true:tmu:0:bits:256:rgb:0:a:identity:tc:3:lm:false:fog:none:blend:one/zero:map:image",
    "imp-stencil-shadow|sort:14:lm:-1:haslm:false:unfog:1:kind:generic:env:none:fogpass:none:diag:|stages:st0:act:true:tmu:0:bits:256:rgb:0:a:identity:tc:3:lm:false:fog:none:blend:one/zero:map:image",
    "imp-dynamic|sort:3:lm:-1:haslm:false:unfog:1:kind:vertex-lit:env:none:fogpass:equal:diag:|stages:st0:act:true:tmu:0:bits:256:rgb:9:a:identity:tc:3:lm:false:fog:none:blend:one/zero:map:image",
    "imp-vertex|sort:3:lm:-3:haslm:false:unfog:1:kind:generic:env:none:fogpass:equal:diag:|stages:st0:act:true:tmu:0:bits:256:rgb:5:a:skip:tc:3:lm:false:fog:none:blend:one/zero:map:image",
    "imp-picture|sort:9:lm:-4:haslm:false:unfog:1:kind:generic:env:none:fogpass:none:diag:|stages:st0:act:true:tmu:0:bits:65637:rgb:6:a:vertex:tc:3:lm:false:fog:alpha:blend:src-alpha/one-minus-src-alpha:map:image",
    "imp-white|sort:3:lm:-2:haslm:false:unfog:2:kind:generic:env:none:fogpass:equal:diag:|stages:st0:act:true:tmu:0:bits:256:rgb:1:a:identity:tc:3:lm:false:fog:none:blend:one/zero:map:whiteimage ;; st1:act:true:tmu:0:bits:19:rgb:2:a:identity:tc:3:lm:false:fog:none:blend:dst-color/zero:map:image",
    "imp-lm|sort:3:lm:7:haslm:true:unfog:1:kind:lightmapped-multitexture:env:modulate:fogpass:equal:diag:|stages:st0:act:true:tmu:0:bits:256:rgb:2:a:identity:tc:2:lm:true:fog:none:blend:one/zero:map:lightmap ;; st1:act:true:tmu:0:bits:19:rgb:2:a:identity:tc:3:lm:false:fog:none:blend:dst-color/zero:map:image",
    "imp-lmbad|RangeError:Implicit lightmap index must be a non-negative int32",
    "fogparm|sort:3:lm:-1:haslm:false:unfog:2:kind:generic:env:none:fogpass:equal:diag:|stages:st0:act:true:tmu:0:bits:256:rgb:1:a:identity:tc:3:lm:false:fog:none:blend:one/zero:map:image ;; st1:act:true:tmu:1:bits:34:rgb:1:a:identity:tc:3:lm:false:fog:none:blend:one/one:map:image",
];
