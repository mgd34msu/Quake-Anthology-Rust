// Generated from /tmp/gamenum_out.json by /tmp/gen_gamenum.py.
// TS oracle: /tmp/gamenum_golden.ts (game-numeric.ts).

/// One recorded observation (`key`, canonical value).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct GameNumObs {
    pub key: &'static str,
    pub value: &'static str,
}

pub struct GameNumCase {
    pub name: &'static str,
    pub obs: &'static [GameNumObs],
}

pub const GAMENUM_CASES: &[&GameNumCase] = &[
    &GameNumCase {
        name: "game-atof",
        obs: &[
            GameNumObs {
                key: "atof0",
                value: "0",
            },
            GameNumObs {
                key: "atof1",
                value: "0",
            },
            GameNumObs {
                key: "atof2",
                value: "42",
            },
            GameNumObs {
                key: "atof3",
                value: "-7.5",
            },
            GameNumObs {
                key: "atof4",
                value: "0.5",
            },
            GameNumObs {
                key: "atof5",
                value: "0.5",
            },
            GameNumObs {
                key: "atof6",
                value: "1.2000000476837158",
            },
            GameNumObs {
                key: "atof7",
                value: "0",
            },
            GameNumObs {
                key: "atof8",
                value: "12",
            },
            GameNumObs {
                key: "atof9",
                value: "0.10000000149011612",
            },
            GameNumObs {
                key: "atof10",
                value: "1",
            },
            GameNumObs {
                key: "atof11",
                value: "3.1399998664855957",
            },
            GameNumObs {
                key: "atof12",
                value: "-0.25",
            },
            GameNumObs {
                key: "atof13",
                value: "12",
            },
            GameNumObs {
                key: "atof14",
                value: "12",
            },
            GameNumObs {
                key: "atof15",
                value: "1",
            },
            GameNumObs {
                key: "atof16",
                value: "0",
            },
            GameNumObs {
                key: "atof17",
                value: "0",
            },
            GameNumObs {
                key: "atof18",
                value: "0",
            },
            GameNumObs {
                key: "atof19",
                value: "5",
            },
            GameNumObs {
                key: "atof20",
                value: "5",
            },
            GameNumObs {
                key: "atof21",
                value: "5",
            },
            GameNumObs {
                key: "atof22",
                value: "123456804880384",
            },
            GameNumObs {
                key: "atof23",
                value: "Infinity",
            },
            GameNumObs {
                key: "atof24",
                value: "0.30000001192092896",
            },
        ],
    },
    &GameNumCase {
        name: "game-atoi",
        obs: &[
            GameNumObs {
                key: "atoi0",
                value: "0",
            },
            GameNumObs {
                key: "atoi1",
                value: "42",
            },
            GameNumObs {
                key: "atoi2",
                value: "-42",
            },
            GameNumObs {
                key: "atoi3",
                value: "123",
            },
            GameNumObs {
                key: "atoi4",
                value: "-2147483648",
            },
            GameNumObs {
                key: "atoi5",
                value: "1661992959",
            },
            GameNumObs {
                key: "atoi6",
                value: "0",
            },
            GameNumObs {
                key: "atoi7",
                value: "0",
            },
            GameNumObs {
                key: "atoi8",
                value: "2147483647",
            },
            GameNumObs {
                key: "atoi9",
                value: "2147483647",
            },
        ],
    },
    &GameNumCase {
        name: "game-scan",
        obs: &[
            GameNumObs {
                key: "scan0",
                value: "0@0",
            },
            GameNumObs {
                key: "scan1",
                value: "5.5@4",
            },
            GameNumObs {
                key: "scan2",
                value: "7@3",
            },
            GameNumObs {
                key: "scan3",
                value: "0@0",
            },
            GameNumObs {
                key: "scan4",
                value: "0@1",
            },
            GameNumObs {
                key: "scan5",
                value: "0@1",
            },
            GameNumObs {
                key: "scan6",
                value: "0@2",
            },
            GameNumObs {
                key: "scan7",
                value: "0@1",
            },
            GameNumObs {
                key: "scan8",
                value: "1@3",
            },
            GameNumObs {
                key: "scan9",
                value: "7.5@4",
            },
            GameNumObs {
                key: "scan10",
                value: "5@2",
            },
        ],
    },
    &GameNumCase {
        name: "game-vec",
        obs: &[
            GameNumObs {
                key: "vec0",
                value: "1,2,3",
            },
            GameNumObs {
                key: "vec1",
                value: "4.5,-2,0",
            },
            GameNumObs {
                key: "vec2",
                value: "10,20,0",
            },
            GameNumObs {
                key: "vec3",
                value: "0,0,0",
            },
            GameNumObs {
                key: "vec4",
                value: "1.5,2,0",
            },
            GameNumObs {
                key: "vec5",
                value: "0,0,5.25",
            },
        ],
    },
    &GameNumCase {
        name: "game-random",
        obs: &[
            GameNumObs {
                key: "g0",
                value: "1",
            },
            GameNumObs {
                key: "g1",
                value: "3534",
            },
            GameNumObs {
                key: "g2",
                value: "1015",
            },
            GameNumObs {
                key: "g3",
                value: "14284",
            },
            GameNumObs {
                key: "g4",
                value: "2653",
            },
            GameNumObs {
                key: "g5",
                value: "1402",
            },
            GameNumObs {
                key: "g6",
                value: "5299",
            },
            GameNumObs {
                key: "g7",
                value: "10840",
            },
            GameNumObs {
                key: "g8",
                value: "24697",
            },
            GameNumObs {
                key: "g9",
                value: "26086",
            },
            GameNumObs {
                key: "g10",
                value: "seed=-505977370",
            },
            GameNumObs {
                key: "g11",
                value: "0.5284280180931091",
            },
            GameNumObs {
                key: "g12",
                value: "0.8791772127151489",
            },
            GameNumObs {
                key: "g13",
                value: "0.03836176544427872",
            },
            GameNumObs {
                key: "g14",
                value: "0.5280312299728394",
            },
            GameNumObs {
                key: "g15",
                value: "0.4775231182575226",
            },
            GameNumObs {
                key: "g16",
                value: "seed=-1968030433",
            },
            GameNumObs {
                key: "g17",
                value: "0.7844783067703247",
            },
            GameNumObs {
                key: "g18",
                value: "-0.6305429339408875",
            },
            GameNumObs {
                key: "g19",
                value: "0.2521134614944458",
            },
            GameNumObs {
                key: "g20",
                value: "0.5817743539810181",
            },
            GameNumObs {
                key: "g21",
                value: "-0.7617114782333374",
            },
            GameNumObs {
                key: "g22",
                value: "seed=1963134784",
            },
            GameNumObs {
                key: "g23",
                value: "seed=0",
            },
            GameNumObs {
                key: "g24",
                value: "1",
            },
        ],
    },
    &GameNumCase {
        name: "game-random-seed-unsafe",
        obs: &[GameNumObs {
            key: "error",
            value: "Game random seed must be a safe integer",
        }],
    },
];
