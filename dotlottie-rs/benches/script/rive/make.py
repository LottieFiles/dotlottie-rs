"""Writes the scenes of `../guest` as projects of Rive's command line tool.

    python3 make.py <new folder>
    rive <new folder>/still2000 --bench=1500 --aot

`--aot` compiles the script ahead of time, and without it is interpreted. The
tool needs no account for this. A script for its web runtime has to be signed,
which does.
"""

import os
import sys

HEAD='''import { Node, Context } from "rive/host";
import { NodeData } from "rive/artboard";
import { Vector } from "rive/vector";
import { Renderer } from "rive/renderer";
'''
MOVE=HEAD+'''
export class Main extends Node {
    nodes: Array<NodeData> = [];
    time: f32 = 0;

    override init(context: Context): bool {
        let artboard = context.artboard();
        if (artboard == null) return false;
        for (let nth = 0; nth < %(count)d; nth++) {
            let node = artboard.node("s" + nth.toString());
            if (node == null) return false;
            this.nodes.push(node);
        }
        context.log("found " + this.nodes.length.toString());
        return true;
    }

    @unchecked
    override advance(seconds: f64): bool {
        this.time += <f32>seconds;
        const time = this.time, nodes = this.nodes;
        for (let nth = 0, count = nodes.length; nth < count; nth++) {
            nodes[nth].setPosition(Vector.xy(
                <f32>(nth %% 100) * 8 + %(add)s,
                <f32><i32>(nth / 100) * 8 + %(add)s));
        }
        return true;
    }

    override draw(renderer: Renderer): void {}
}
'''
IDLE=HEAD+'''
export class Main extends Node {
    override advance(seconds: f64): bool { return true; }
    override draw(renderer: Renderer): void {}
}
'''
MATH=HEAD+'''
const SIDE: f32 = 800, PULL: f32 = 60, DRAG: f32 = 0.4;

export class Main extends Node {
    x: StaticArray<f32> = new StaticArray<f32>(10000);
    y: StaticArray<f32> = new StaticArray<f32>(10000);
    vx: StaticArray<f32> = new StaticArray<f32>(10000);
    vy: StaticArray<f32> = new StaticArray<f32>(10000);
    seed: u32 = 0x9E3779B9;

    some(to: StaticArray<f32>, scale: f32, from: f32): void {
        for (let nth = 0; nth < 10000; nth++) {
            this.seed ^= this.seed << 13;
            this.seed ^= this.seed >> 17;
            this.seed ^= this.seed << 5;
            to[nth] = <f32>this.seed / <f32>u32.MAX_VALUE * scale + from;
        }
    }

    override init(context: Context): bool {
        this.some(this.x, SIDE, 0);
        this.some(this.y, SIDE, 0);
        this.some(this.vx, 200, -100);
        this.some(this.vy, 200, -100);
        return true;
    }

    override advance(seconds: f64): bool {
        step(this.x, this.vx, <f32>seconds);
        step(this.y, this.vy, <f32>seconds);
        return true;
    }

    override draw(renderer: Renderer): void {}
}

@unchecked
function step(at: StaticArray<f32>, speed: StaticArray<f32>, delta: f32): void {
    const slow: f32 = 1 - DRAG * delta, pull: f32 = PULL * delta;
%(body)s
}
'''
SCALAR='''    for (let nth = 0; nth < 10000; nth++) {
        const fromMiddle: f32 = (at[nth] - SIDE / 2) * (1 / SIDE);
        let v: f32 = (speed[nth] - fromMiddle * pull) * slow;
        const p: f32 = at[nth] + v * delta;
        if (p < 0 || p > SIDE) v = -v;
        at[nth] = min<f32>(max<f32>(p, 0), SIDE);
        speed[nth] = v;
    }'''
SIMD='''    const slows = f32x4.splat(slow), pulls = f32x4.splat(pull), deltas = f32x4.splat(delta);
    const zero = f32x4.splat(0), side = f32x4.splat(SIDE);
    const middle = f32x4.splat(SIDE / 2), scale = f32x4.splat(1 / SIDE);
    let a = changetype<usize>(at), s = changetype<usize>(speed);
    for (const end = a + 40000; a < end; a += 16, s += 16) {
        const from = v128.load(a);
        const fromMiddle = f32x4.mul(f32x4.sub(from, middle), scale);
        let v = f32x4.mul(f32x4.sub(v128.load(s), f32x4.mul(fromMiddle, pulls)), slows);
        const p = f32x4.add(from, f32x4.mul(v, deltas));
        const isOut = v128.or(f32x4.lt(p, zero), f32x4.gt(p, side));
        v = v128.bitselect(f32x4.neg(v), v, isOut);
        v128.store(a, f32x4.pmin(side, f32x4.pmax(zero, p)));
        v128.store(s, v);
    }'''


def project(name, script, count):
    folder = os.path.join(sys.argv[1], name)
    os.makedirs(folder)
    open(f'{folder}/main.as', 'w').write(script)
    open(f'{folder}/rive.yaml', 'w').write(f'name: {name}\nscripting: wasm\n')
    shapes=''.join(f'''
        <Shape x="{n%100*8}" y="{n//100*8}" name="s{n}" id="0:{1000+n}">
            <Rectangle width="6" height="6" name="Path"/>
            <Fill name="Fill"><SolidColor colorValue="FF{(0x3366CC^(n*0x9E3779))&0xFFFFFF:06X}" name="Color"/></Fill>
        </Shape>''' for n in range(count))
    open(f'{folder}/scene.rml', 'w').write(f'''<Rive version="1" kind="fragment">
    <Artboard width="800" height="800" styleId="0:5" name="Artboard" id="0:2">
        <LayoutComponentStyle name="Artboard Style" id="0:5"/>{shapes}
        <ScriptedDrawable x="0" y="0" scriptAssetId="0:83" name="Script" id="0:12"/>
    </Artboard>
    <ScriptAsset file="main.as" name="main" id="0:83"/>
</Rive>
''')


for n in (2000, 10000):
    project(f'move{n}', MOVE%dict(count=n,add='time'), n)
    project(f'still{n}', MOVE%dict(count=n,add='0'), n)
    project(f'idle{n}', IDLE, n)
project('idle0', IDLE, 0)
project('mathscalar', MATH%dict(body=SCALAR), 0)
project('mathsimd', MATH%dict(body=SIMD), 0)
