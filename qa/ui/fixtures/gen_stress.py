#!/usr/bin/env python3
"""Write the ferro-cli script that builds qa/ui/fixtures/stress.fro: 500
closed 4 x 3 m rooms (2000 walls) on a 25 x 20 grid and 250 two-segment
pipe runs above them (500 straight pipe segments plus their elbows).

    python3 qa/ui/fixtures/gen_stress.py > /tmp/stress.json
    cargo run --release -p ferro-cli -- run /tmp/stress.json --out qa/ui/fixtures/stress.fro
"""
import json


def point(x, y):
    return {"x": x, "y": y, "z": 3300}


def main():
    steps = [{"id": "l1", "tool": "create_level", "args": {"name": "Ground", "elevation": 0}}]
    lvl = {"$ref": "l1.result.element"}
    for i in range(25):
        for j in range(20):
            x, y = i * 6000, j * 5000
            steps.append({"tool": "create_walls", "args": {
                "points": [[x, y], [x + 4000, y], [x + 4000, y + 3000], [x, y + 3000]],
                "closed": True, "height": 3000, "level": lvl}})
    for k in range(250):
        x, y = (k % 25) * 6000 + 500, (k // 25) * 10000 + 1500
        steps.append({"tool": "create_pipe", "args": {
            "level": lvl,
            "points": [point(x, y), point(x + 3000, y), point(x + 3000, y + 4000)],
            "size": {"diameter": 50}}})
    print(json.dumps(steps, indent=0))


if __name__ == "__main__":
    main()
