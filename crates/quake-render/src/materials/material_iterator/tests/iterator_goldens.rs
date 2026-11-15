// SPDX-License-Identifier: GPL-2.0-or-later
#![allow(dead_code)]

pub const OBS: &[&str] = &[
    "nocollapse|generic|none|274|rgb:2|a:identity|fog:none|bundles:act:0:-|blend:one/zero ;; 357|rgb:2|a:identity|fog:none|bundles:act:0:-|blend:one/zero",
    "collapse-mod0|generic|modulate|256|rgb:2|a:identity|fog:none|bundles:act:0:-+act:0:-|blend:one/zero",
    "collapse-modff|generic|modulate|275|rgb:2|a:identity|fog:none|bundles:act:0:-+act:0:-|blend:dst-color/zero",
    "collapse-add|generic|add|256|rgb:2|a:identity|fog:none|bundles:act:0:-+act:0:-|blend:one/zero",
    "collapse-addid|generic|none|256|rgb:2|a:identity|fog:none|bundles:act:0:-|blend:one/zero ;; 290|rgb:2|a:identity|fog:none|bundles:act:0:-|blend:one/zero",
    "collapse-addwave|generic|none|256|rgb:8|a:identity|fog:none|bundles:act:0:-|blend:one/zero ;; 290|rgb:8|a:identity|fog:none|bundles:act:0:-|blend:one/zero",
    "collapse-adddiff|generic|none|256|rgb:9|a:identity|fog:none|bundles:act:0:-|blend:one/zero ;; 290|rgb:9|a:identity|fog:none|bundles:act:0:-|blend:one/zero",
    "wave-block|generic|none|256|rgb:8|a:identity|fog:none|bundles:act:0:-|blend:one/zero ;; 275|rgb:8|a:identity|fog:none|bundles:act:0:-|blend:one/zero",
    "wave-ok|generic|modulate|256|rgb:8|a:identity|fog:none|bundles:act:0:-+act:0:-|blend:one/zero",
    "portal-block|generic|none|256|rgb:2|a:portal|fog:none|bundles:act:0:-|blend:one/zero ;; 275|rgb:2|a:portal|fog:none|bundles:act:0:-|blend:one/zero",
    "lm-swap|generic|modulate|275|rgb:2|a:identity|fog:none|bundles:act:0:-+act:1:lm|blend:dst-color/zero",
    "inactive|generic|none|256|rgb:2|a:identity|fog:none|bundles:ina:-|blend:one/zero ;; 275|rgb:2|a:identity|fog:none|bundles:act:0:-|blend:one/zero",
    "fast-vlit|vertex-lit|none|274|rgb:9|a:identity|fog:none|bundles:act:0:-|blend:one/zero",
    "fast-vlit-poly|generic|none|274|rgb:9|a:identity|fog:none|bundles:act:0:-|blend:one/zero",
    "fast-vlit-deform|generic|none|274|rgb:9|a:identity|fog:none|bundles:act:0:-|blend:one/zero",
    "fast-lm|lightmapped-multitexture|modulate|275|rgb:2|a:identity|fog:none|bundles:act:0:-+act:0:lm|blend:dst-color/zero",
    "fast-lm-add|generic|add|256|rgb:2|a:identity|fog:none|bundles:act:0:-+act:0:lm|blend:one/zero",
    "sky-kind|sky|none|274|rgb:2|a:identity|fog:none|bundles:act:0:-|blend:one/zero",
    "voodoo-same|generic|none|256|rgb:2|a:identity|fog:none|bundles:act:0:-|blend:one/zero ;; 275|rgb:2|a:identity|fog:none|bundles:act:0:-|blend:one/zero",
    "voodoo-diff|generic|modulate|256|rgb:2|a:identity|fog:none|bundles:act:0:-+act:1:-|blend:one/zero",
    "mt-off|generic|none|256|rgb:2|a:identity|fog:none|bundles:act:0:-|blend:one/zero ;; 275|rgb:2|a:identity|fog:none|bundles:act:0:-|blend:one/zero",
];
