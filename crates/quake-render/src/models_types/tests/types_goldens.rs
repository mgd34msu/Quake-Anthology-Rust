// SPDX-License-Identifier: GPL-2.0-or-later
#![allow(dead_code)]

pub const EXPECTED: &[&str] = &[
    "img1|{\"kind\":\"indexed8\",\"levels\":[{\"width\":4,\"height\":2,\"pixels\":[1,2,3,4,5,6,7,8]}],\"palette\":{\"source\":\"pal\",\"colors\":[1,2,3]},\"transparency\":{\"kind\":\"opaque\"},\"fullbright\":null,\"translation\":null}",
    "img2|{\"kind\":\"indexed8\",\"levels\":[{\"width\":4,\"height\":2,\"pixels\":[1,2,3,4,5,6,7,8]}],\"palette\":{\"source\":\"pal\",\"colors\":[1,2,3]},\"transparency\":{\"kind\":\"index\",\"index\":255},\"fullbright\":{\"first\":224,\"last\":254},\"translation\":null}",
    "img3|{\"kind\":\"indexed8\",\"levels\":[{\"width\":4,\"height\":2,\"pixels\":[1,2,3,4,5,6,7,8]}],\"palette\":{\"source\":\"pal\",\"colors\":[1,2,3]},\"transparency\":{\"kind\":\"index\",\"index\":5},\"fullbright\":{\"first\":224,\"last\":255},\"translation\":[9,9]}",
    "byte|127.500000000000,63.7500000000000,255.000000000000,0.00000000000000",
];
