// @generated from /tmp/fog_golden.ts via Bun; do not edit by hand.
// Oracle expectations for legacy fog math + Q1 entities.
#![allow(dead_code)]

/// One recorded observation (`key`, canonical value).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FogObs {
    pub key: &'static str,
    pub value: &'static str,
}

pub struct FogCase {
    pub name: &'static str,
    pub obs: &'static [FogObs],
}

pub const FOG_CASES: &[&FogCase] = &[&FogCase {
    name: "fog",
    obs: &[
        FogObs {
            key: "global-0-0",
            value: "0",
        },
        FogObs {
            key: "global-0-1",
            value: "0",
        },
        FogObs {
            key: "global-0-7.5",
            value: "0",
        },
        FogObs {
            key: "global-0-40",
            value: "0",
        },
        FogObs {
            key: "global-0.04-0",
            value: "0",
        },
        FogObs {
            key: "global-0.04-1",
            value: "0.0015987206823936395",
        },
        FogObs {
            key: "global-0.04-7.5",
            value: "0.08606881472877181",
        },
        FogObs {
            key: "global-0.04-40",
            value: "0.9226952595567003",
        },
        FogObs {
            key: "global-0.25-0",
            value: "0",
        },
        FogObs {
            key: "global-0.25-1",
            value: "0.06058693718652419",
        },
        FogObs {
            key: "global-0.25-7.5",
            value: "0.9702707836138412",
        },
        FogObs {
            key: "global-0.25-40",
            value: "1",
        },
        FogObs {
            key: "global-1-0",
            value: "0",
        },
        FogObs {
            key: "global-1-1",
            value: "0.6321205588285577",
        },
        FogObs {
            key: "global-1-7.5",
            value: "1",
        },
        FogObs {
            key: "global-1-40",
            value: "1",
        },
        FogObs {
            key: "hfrac-0-0-40",
            value: "0",
        },
        FogObs {
            key: "hfrac-0-0-4",
            value: "0",
        },
        FogObs {
            key: "hfrac-0-0--20",
            value: "0",
        },
        FogObs {
            key: "hfrac-0-4-40",
            value: "0",
        },
        FogObs {
            key: "hfrac-0-4-4",
            value: "0",
        },
        FogObs {
            key: "hfrac-0-4--20",
            value: "0.3333333333333333",
        },
        FogObs {
            key: "hfrac-1-0-40",
            value: "0.025",
        },
        FogObs {
            key: "hfrac-1-0-4",
            value: "0.25",
        },
        FogObs {
            key: "hfrac-1-0--20",
            value: "0",
        },
        FogObs {
            key: "hfrac-1-4-40",
            value: "0",
        },
        FogObs {
            key: "hfrac-1-4-4",
            value: "0",
        },
        FogObs {
            key: "hfrac-1-4--20",
            value: "0.2916666666666667",
        },
        FogObs {
            key: "hfrac-20-0-40",
            value: "0.5",
        },
        FogObs {
            key: "hfrac-20-0-4",
            value: "1",
        },
        FogObs {
            key: "hfrac-20-0--20",
            value: "0",
        },
        FogObs {
            key: "hfrac-20-4-40",
            value: "0.3333333333333333",
        },
        FogObs {
            key: "hfrac-20-4-4",
            value: "0",
        },
        FogObs {
            key: "hfrac-20-4--20",
            value: "0",
        },
        FogObs {
            key: "hfrac--5-0-40",
            value: "0",
        },
        FogObs {
            key: "hfrac--5-0-4",
            value: "0",
        },
        FogObs {
            key: "hfrac--5-0--20",
            value: "0.25",
        },
        FogObs {
            key: "hfrac--5-4-40",
            value: "0",
        },
        FogObs {
            key: "hfrac--5-4-4",
            value: "0",
        },
        FogObs {
            key: "hfrac--5-4--20",
            value: "0.5416666666666666",
        },
        FogObs {
            key: "hfrac-3-0-40",
            value: "0.075",
        },
        FogObs {
            key: "hfrac-3-0-4",
            value: "0.75",
        },
        FogObs {
            key: "hfrac-3-0--20",
            value: "0",
        },
        FogObs {
            key: "hfrac-3-4-40",
            value: "0",
        },
        FogObs {
            key: "hfrac-3-4-4",
            value: "0",
        },
        FogObs {
            key: "hfrac-3-4--20",
            value: "0.20833333333333334",
        },
        FogObs {
            key: "hdir-0",
            value: "0.00001",
        },
        FogObs {
            key: "hdir-1",
            value: "1",
        },
        FogObs {
            key: "hdir--1",
            value: "-1",
        },
        FogObs {
            key: "hdir-0.5",
            value: "0.5",
        },
        FogObs {
            key: "hext-0-10-2-0.1",
            value: "0.9999998032783164",
        },
        FogObs {
            key: "hdepth-0-10",
            value: "0.18126921126242673",
        },
        FogObs {
            key: "hext-20--5-0-0.05",
            value: "0",
        },
        FogObs {
            key: "hdepth-20--5",
            value: "0",
        },
        FogObs {
            key: "hext-40-100-10-1",
            value: "1.871836019518014e-13",
        },
        FogObs {
            key: "hdepth-40-100",
            value: "1.871321913072851e-13",
        },
        FogObs {
            key: "q1color-0",
            value: "(0.9,0.8,0.7)",
        },
        FogObs {
            key: "q1color-5",
            value: "(0.8989326992585527,0.7992376423275376,0.6995425853965225)",
        },
        FogObs {
            key: "q1color-20",
            value: "(0.8831170850949612,0.7879407750678294,0.6927644650406976)",
        },
        FogObs {
            key: "q2color-skyfalse",
            value: "(0.42451403826747164,0.41092379993508404,0.3973335616026964)",
        },
        FogObs {
            key: "q2color-skytrue",
            value: "(0.26225701913373584,0.305461899967542,0.34866678080134816)",
        },
        FogObs {
            key: "q2flat-skyfalse",
            value: "(0.899500156217453,0.7996251171630898,0.6997500781087265)",
        },
        FogObs {
            key: "q2flat-skytrue",
            value: "(0.4997500781087265,0.49981255858154494,0.49987503905436326)",
        },
        FogObs {
            key: "state-init",
            value: "(0.3,0.3,0.3):0",
        },
        FogObs {
            key: "state-instant",
            value: "(0.1,0.2,0.3):0.4",
        },
        FogObs {
            key: "state-half-t0",
            value: "(0.1,0.2,0.3):0.4",
        },
        FogObs {
            key: "state-half-t0.5",
            value: "(0.30000000000000004,0.375,0.45):0.5",
        },
        FogObs {
            key: "state-half-t1",
            value: "(0.5,0.55,0.6000000000000001):0.6000000000000001",
        },
        FogObs {
            key: "state-half-t2",
            value: "(0.9,0.8999999999999999,0.9000000000000001):0.8",
        },
        FogObs {
            key: "state-half-t3",
            value: "(0.9,0.8999999999999999,0.9000000000000001):0.8",
        },
        FogObs {
            key: "state-zero-duration",
            value: "(0,0,0):0.19999999999999996",
        },
        FogObs {
            key: "state-captured",
            value: "(0.9,0.8999999999999999,0.9000000000000001):0.8->0.2",
        },
        FogObs {
            key: "state-installed",
            value: "(0,0,0):0.19999999999999996",
        },
        FogObs {
            key: "entities-one",
            value: "classname=worldspawn|fog=0.2 0.1 0.2 0.3",
        },
        FogObs {
            key: "entities-two",
            value: "classname=worldspawn",
        },
        FogObs {
            key: "entities-two",
            value: "classname=info_player_start|origin=0 0 0",
        },
        FogObs {
            key: "entities-comments",
            value: "classname=worldspawn",
        },
        FogObs {
            key: "entities-unquoted",
            value: "classname=worldspawn",
        },
        FogObs {
            key: "entities-underscore",
            value: "classname=worldspawn|_fog=0.3 0.4 0.5 0.6",
        },
        FogObs {
            key: "entities-nofog",
            value: "classname=worldspawn|message=hello there",
        },
        FogObs {
            key: "worldfog-none",
            value: "0:(0.3,0.3,0.3)->0:(0.3,0.3,0.3)@0+0",
        },
        FogObs {
            key: "worldfog-standard",
            value: "0:(0.3,0.3,0.3)->0.5:(0.1,0.2,0.3)@0+0",
        },
        FogObs {
            key: "worldfog-partial",
            value: "0:(0.3,0.3,0.3)->0.5:(0.3,0.3,0.3)@0+0",
        },
        FogObs {
            key: "worldfog-underscored",
            value: "0:(0.3,0.3,0.3)->0.25:(0.4,0.5,0.6)@0+0",
        },
        FogObs {
            key: "worldfog-bad",
            value: "0:(0.3,0.3,0.3)->0.5:(0.3,0.3,0.3)@0+0",
        },
        FogObs {
            key: "worldfog-other-first",
            value: "0:(0.3,0.3,0.3)->0:(0.3,0.3,0.3)@0+0",
        },
    ],
}];
