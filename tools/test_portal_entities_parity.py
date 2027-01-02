#!/usr/bin/env python3
"""Every kind of entity through a Nether portal and an End gateway, tick by tick, on Mojang's dedicated server and on
Horizon's.

Both servers get the same scene: a flat world, eight pairs of linked portals, and ticks that are stepped one at a
time. After each tick the harness asks the console which level each entity is in, and for its `Pos`, `Motion`,
`PortalCooldown` and `Tags`. All of them have to be the same on both.

- slowly: put into the portal at 0.3 blocks a tick, from the Overworld into the Nether, whose tick comes later in the
  same server tick, and back. Once more with a younger boat in the level, as Horizon ticks each kind by itself.
- fast: a projectile at 2.6 blocks a tick through the portal, with a wall or a husk right behind it or a husk before
  it: it goes through or hits, whichever comes first. The husk's health tells. Once more with nothing there, out of the
  chunks that tick.
- gateway: both again through an End gateway of the Overworld with an exact exit in the same chunks, and two entities
  in one gateway, which takes only the one that joined first.
- at a gateway: where a shot's blast or cloud is when it hits behind one, tripwires at both ends, piercing arrows,
  riders, entities on portal cooldown, and the edge of the chunks that tick.

  test_portal_entities_parity.py [--binary HORIZON] [--out DIR] [--only KIND,KIND]
"""
import argparse
import json
import os
import re
import shutil
import subprocess
import time
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path

try:
    from . import fast_bins, lab, test_rust_parity as base
    from .test_dedicated_server_parity import Server, free_port, game_time
    from .test_server_world_gen_parity import escape
except ImportError:
    import fast_bins
    import lab
    import test_rust_parity as base
    from test_dedicated_server_parity import Server, free_port, game_time
    from test_server_world_gen_parity import escape

OVERWORLD, NETHER = LEVELS = ('minecraft:overworld', 'minecraft:the_nether')
LANES = 8
# The inner lower corner of each lane's portal, two blocks wide along x and three high. A lane is 64 blocks of the
# Nether from the next, so that a portal only finds its own.
CORNER = {OVERWORLD: lambda lane: (4096 + 512 * lane, 101, 4096), NETHER: lambda lane: (512 + 64 * lane, 101, 512)}

# An End gateway of each lane and its exit, from the lane's corner. What leaves the exit flies over the portal.
GATEWAY, GATEWAY_EXIT = (0, 1, 5), (5, 9, -6)


def spot(lane, offset):
    """A place of the Overworld's lane, from its corner."""
    return tuple(a + b for a, b in zip(CORNER[OVERWORLD](lane), offset, strict=True))


DRIFT = 'Motion:[0.0d,0.0d,0.3d]'
FLOATS = 'NoGravity:1b,' + DRIFT
FIREBALL = 'acceleration_power:0.0d,' + DRIFT
STONE = '{id:"minecraft:stone",count:1}'
SLOWLY = {
    'ender_pearl': FLOATS, 'snowball': FLOATS, 'egg': FLOATS, 'experience_bottle': FLOATS, 'splash_potion': FLOATS,
    'lingering_potion': FLOATS, 'arrow': FLOATS, 'spectral_arrow': FLOATS, 'trident': FLOATS,
    'small_fireball': FIREBALL, 'fireball': FIREBALL, 'wither_skull': FIREBALL, 'dragon_fireball': FIREBALL,
    'wind_charge': FIREBALL, 'breeze_wind_charge': FIREBALL, 'shulker_bullet': FLOATS + ',Steps:20',
    'firework_rocket': 'LifeTime:100,ShotAtAngle:1b,' + DRIFT, 'llama_spit': FLOATS, 'eye_of_ender': DRIFT,
    'item': FLOATS + ',Item:' + STONE, 'experience_orb': FLOATS + ',Value:3s', 'tnt': FLOATS + ',fuse:80s',
    'falling_block': FLOATS + ',Time:1,BlockState:{Name:"minecraft:sand"}', 'end_crystal': 'ShowBottom:0b',
    'armor_stand': DRIFT, 'chicken': 'NoAI:1b', 'villager': 'NoAI:1b', 'minecart': FLOATS, 'hopper_minecart': FLOATS,
    'tnt_minecart': FLOATS, 'oak_boat': FLOATS, 'oak_chest_boat': FLOATS, 'block_display': 'width:1.0f',
    'area_effect_cloud': 'Duration:200,Radius:1.0f,Age:0', 'marker': 'data:{}',
}
FAST = {
    'ender_pearl': '', 'snowball': '', 'egg': '', 'splash_potion': '', 'arrow': '', 'trident': '',
    'small_fireball': 'acceleration_power:0.0d,', 'fireball': 'acceleration_power:0.0d,',
    'wind_charge': 'acceleration_power:0.0d,', 'shulker_bullet': 'NoGravity:1b,Steps:20,',
    'firework_rocket': 'LifeTime:100,ShotAtAngle:1b,',
}
IMPACTS = {
    'fireball': 'acceleration_power:0.0d,', 'wither_skull': 'acceleration_power:0.0d,',
    'dragon_fireball': 'acceleration_power:0.0d,', 'wind_charge': 'acceleration_power:0.0d,', 'snowball': '',
    'splash_potion': 'Item:{id:"splash_potion",count:1,components:{potion_contents:{potion:"strong_healing"}}},',
    'lingering_potion': 'Item:{id:"lingering_potion",count:1,components:{potion_contents:{potion:"poison"}}},',
}
# Not a zombie, which burns in the sun.
HUSK = '{NoAI:1b,Silent:1b,NoGravity:1b,PortalCooldown:1000,Tags:["%s"]}'
PROPERTIES = {
    'server-ip': '127.0.0.1', 'online-mode': 'false', 'white-list': 'false', 'level-type': 'minecraft:flat',
    'level-seed': '1', 'generate-structures': 'false', 'view-distance': '2', 'simulation-distance': '2',
    'spawn-protection': '0', 'pause-when-empty-seconds': '-1', 'max-tick-time': '-1', 'difficulty': 'easy',
}


class World:
    def __init__(self, command, out, label):
        directory = out / label
        shutil.rmtree(directory, ignore_errors=True)
        directory.mkdir(parents=True)
        properties = dict(PROPERTIES, **{'server-port': str(free_port())})
        (directory / 'server.properties').write_text(
            ''.join(f'{k}={escape(v)}\n' for k, v in properties.items()), encoding='iso-8859-1')
        (directory / 'eula.txt').write_text('eula=true\n')
        self.server, self.marks = Server(command, directory, label), 0

    def __call__(self, *commands, timeout=120):
        """What the console answers to the commands."""
        return self.answers([commands], timeout)[0]

    def answers(self, groups, timeout=120):
        """One answer per command group, including empty answers. Only wait for the last marker."""
        batch, marks = [], []
        for commands in groups:
            self.marks += 1
            marks.append(f'portal-mark-{self.marks}.')
            batch.extend(commands)
            batch.append('say ' + marks[-1])
        begin = len(self.server.lines)
        self.server.console('\n'.join(batch))
        try:
            self.server.wait_for(re.escape(marks[-1]) + '$', timeout, start=begin)
        except AssertionError as error:
            raise AssertionError(f'{self.server.log_path.name}: no answer to {groups} in {timeout} s') from error
        lines = iter(self.server.lines[begin:])
        answers = []
        for commands, mark in zip(groups, marks, strict=True):
            answer = []
            for line in lines:
                if line.endswith(mark):
                    break
                answer.append(line)
            else:
                raise AssertionError(f'{self.server.log_path.name}: missing {mark} after {commands}')
            answers.append(answer)
        return answers

    def step(self, ticks=1):
        until = game_time(self.server) + ticks
        self(f'tick step {ticks}')
        deadline = time.monotonic() + 60
        while game_time(self.server) < until:
            assert time.monotonic() < deadline, f'{self.server.log_path.name}: the ticks were not stepped'

    def build(self):
        self('gamerule spawn_mobs false', 'gamerule advance_time false', 'gamerule advance_weather false',
             'gamerule random_tick_speed 0')
        corners = [(level, *CORNER[level](lane)) for level in LEVELS for lane in range(LANES)]
        for level, x, _, z in corners:
            self(f'execute in {level} run forceload add {x - 9} {z - 9} {x + 9} {z + 9}')
        deadline = time.monotonic() + 300
        for level, x, y, z in corners:
            for cx, cz in ((x - 9, z - 9), (x - 9, z + 9), (x + 9, z - 9), (x + 9, z + 9)):
                while not any('Test passed' in line for line in self(f'execute in {level} if loaded {cx} {y} {cz}')):
                    assert time.monotonic() < deadline, f'{level}: the chunk at {cx} {cz} did not load'
        for level, x, y, z in corners:
            self(*(f'execute in {level} run {command}' for command in (
                f'fill {x - 8} {y - 1} {z - 8} {x + 9} {y + 6} {z + 8} air',
                f'fill {x - 8} {y - 2} {z - 8} {x + 9} {y - 2} {z + 8} obsidian',
                f'fill {x - 1} {y - 1} {z} {x + 2} {y + 3} {z} obsidian',
                f'fill {x} {y} {z} {x + 1} {y + 2} {z} nether_portal[axis=x]')))
        self('tick freeze')

    def gateways(self, lanes, behind='air'):
        """A new End gateway, which is not cooling down, in each of so many lanes, with a block right behind it."""
        for lane in range(lanes):
            x, y, z = spot(lane, GATEWAY)
            to = ','.join(map(str, spot(lane, GATEWAY_EXIT)))
            self(*(f'execute in {OVERWORLD} run {command}' for command in (
                f'setblock {x} {y} {z} air', f'setblock {x} {y} {z + 1} {behind}',
                f'setblock {x} {y} {z} end_gateway{{Age:300L,ExactTeleport:1b,exit_portal:[I;{to}]}}')))

    def front_row(self, way):
        """Takes the chunks before the Overworld's portals from the ones that tick (`remove`), or back to them (`add`).
        The portals stand in the first row of theirs."""
        for x, _, z in map(CORNER[OVERWORLD], range(LANES)):
            self(f'execute in {OVERWORLD} run forceload {way} {x - 9} {z - 9} {x + 9} {z - 9}')
        self.step(3)

    def summon(self, level, kind, at, nbt):
        answer = self(f'execute in {level} run summon minecraft:{kind} {" ".join(map(str, at))} {nbt}')
        assert any('Summoned' in line for line in answer), f'{kind} was not summoned: {answer}'

    def clear(self):
        self(*(f'execute in {level} run kill @e[type=!player,distance=0..]' for level in LEVELS))
        self.step(3)

    def read(self, tags):
        """Read all lanes while frozen. Keep the first entity per tag in level order, or None once gone."""
        queries = [(tag, level) for tag in tags for level in LEVELS]
        answers = self.answers([(f'execute in {level} run data get entity @e[tag={tag},limit=1,distance=0..]',)
                                for tag, level in queries])
        found = dict.fromkeys(tags)
        for (tag, level), lines in zip(queries, answers, strict=True):
            if found[tag] is not None:
                continue
            for line in lines:
                if (at := line.find('has the following entity data: ')) >= 0:
                    found[tag] = dict(level=level, **fields(line[at:]))
                    break
        return found

    def follow(self, lanes, ticks, pairs=False):
        """What each lane's entity, and its second one or the health of its husk, is after each of so many single ticks."""
        seen = {name: [] for name in lanes}
        tags = [f'{prefix}{lane}' for lane in range(len(lanes)) for prefix in ('t', 'h')]
        for _ in range(ticks):
            self.step()
            entities = self.read(tags)
            for lane, name in enumerate(lanes):
                entity, husk = entities[f't{lane}'], entities[f'h{lane}']
                seen[name].append(dict(entity=entity, other=husk) if pairs else
                                  dict(entity=entity, husk=husk and husk['Health']))
        self.clear()
        return seen


def fields(data):
    def numbers(name):
        found = re.search(rf'\b{name}: \[([^\]]*)\]', data)
        return found and [float(v.rstrip('d')) for v in found.group(1).split(', ')]

    def number(name):
        found = re.search(rf'\b{name}: (-?[\d.]+)', data)
        return found and float(found.group(1))
    tags = re.search(r'\bTags: \[([^\]]*)\]', data)
    return dict(Pos=numbers('Pos'), Motion=numbers('Motion'), PortalCooldown=number('PortalCooldown'),
                Health=number('Health'), Tags=tags and tags.group(1))


def groups(kinds):
    kinds = list(kinds)
    return (kinds[at:at + LANES] for at in range(0, len(kinds), LANES))


def run(command, out, label, only):
    world, seen = World(command, out, label), {}
    slowly = {k: v for k, v in SLOWLY.items() if not only or k in only}
    fast = {k: v for k, v in FAST.items() if not only or k in only}
    try:
        world.server.wait_for(r'Done \(')
        world.build()
        # First of all, since a trip from the Nether keeps the chunks around its end ticking for 300 ticks.
        world.front_row('remove')
        for kinds in groups(fast):
            lanes = []
            for lane, kind in enumerate(kinds):
                x, y, z = CORNER[OVERWORLD](lane)
                nbt = f'{{{fast[kind]}Motion:[0.0d,0.0d,-2.6d],Tags:["t{lane}"]}}'
                world.summon(OVERWORLD, kind, (x + 1.0, y + 1.0, z + 1.5), nbt)
                lanes.append(f'{kind} at 2.6 blocks a tick, out of the chunks that tick')
            seen.update(world.follow(lanes, 3))
        world.front_row('add')
        for level, younger in ((OVERWORLD, False), (NETHER, False), (OVERWORLD, True)):
            for kinds in groups(slowly):
                lanes = []
                for lane, kind in enumerate(kinds):
                    x, y, z = CORNER[level](lane)
                    world.summon(level, kind, (x + 1.0, y + 0.2, z + 0.5), f'{{{slowly[kind]},Tags:["t{lane}"]}}')
                    lanes.append(f'{kind} from {level}' + (', with a younger boat' if younger else ''))
                if younger:
                    x, y, z = CORNER[level](0)
                    world.summon(level, 'oak_boat', (x + 6.5, y - 1.0, z + 6.5), '{}')
                seen.update(world.follow(lanes, 6))
        for scene in ('a wall behind', 'a husk behind', 'a husk before'):
            for kinds in groups(fast):
                lanes = []
                for lane, kind in enumerate(kinds):
                    x, y, z = CORNER[OVERWORLD](lane)
                    behind = 'obsidian' if scene == 'a wall behind' else 'air'
                    world(f'execute in {OVERWORLD} run fill {x} {y} {z + 1} {x + 1} {y + 2} {z + 1} {behind}')
                    before = scene == 'a husk before'
                    if scene != 'a wall behind':
                        husk = (x + 1.0, y + 0.0, z + (-0.6 if before else 1.6))
                        world.summon(OVERWORLD, 'husk', husk, HUSK % f'h{lane}')
                    start = (x + 1.0, y + 1.0, z - (2.0 if before else 1.0))
                    nbt = f'{{{fast[kind]}Motion:[0.0d,0.0d,2.6d],Tags:["t{lane}"]}}'
                    world.summon(OVERWORLD, kind, start, nbt)
                    lanes.append(f'{kind} at 2.6 blocks a tick, {scene}')
                seen.update(world.follow(lanes, 3))
        seen.update(through_gateways(world, slowly, fast))
        return seen
    finally:
        world.server.stop()


def through_gateways(world, slowly, fast):
    """The trips of `run` through an End gateway, which has no side that matters."""
    def at(lane, dy, dz):
        x, y, z = spot(lane, GATEWAY)
        return x + 0.5, y + dy, z + dz

    seen = {}
    for younger in (False, True):
        for kinds in groups(slowly):
            world.gateways(len(kinds))
            lanes = []
            for lane, kind in enumerate(kinds):
                world.summon(OVERWORLD, kind, at(lane, 0.2, 0.5), f'{{{slowly[kind]},Tags:["t{lane}"]}}')
                lanes.append(f'{kind} in a gateway' + (', with a younger boat' if younger else ''))
            if younger:
                x, y, z = CORNER[OVERWORLD](0)
                world.summon(OVERWORLD, 'oak_boat', (x + 6.5, y - 1.0, z + 6.5), '{}')
            seen.update(world.follow(lanes, 6))
    for scene in ('nothing behind', 'a wall behind', 'a husk behind', 'a husk before'):
        for kinds in groups(fast):
            world.gateways(len(kinds), 'obsidian' if scene == 'a wall behind' else 'air')
            lanes = []
            for lane, kind in enumerate(kinds):
                before = scene == 'a husk before'
                if 'husk' in scene:
                    world.summon(OVERWORLD, 'husk', at(lane, -1.0, -0.6 if before else 1.6), HUSK % f'h{lane}')
                nbt = f'{{{fast[kind]}Motion:[0.0d,0.0d,2.6d],Tags:["t{lane}"]}}'
                world.summon(OVERWORLD, kind, at(lane, 0.3, -2.0 if before else -1.0), nbt)
                lanes.append(f'{kind} at 2.6 blocks a tick into a gateway, {scene}')
            seen.update(world.follow(lanes, 3))
    seen.update(at_gateways(world, slowly, fast, at))
    pairs = [pair for pair in (('arrow', 'tnt'), ('tnt', 'arrow'), ('experience_orb', 'snowball'),
                               ('falling_block', 'item'), ('chicken', 'experience_orb'), ('end_crystal', 'chicken'))
             if all(kind in slowly for kind in pair)]
    for pair_group in groups(pairs):
        world.gateways(len(pair_group))
        lanes = []
        for lane, pair in enumerate(pair_group):
            for tag, kind in zip('th', pair, strict=True):
                world.summon(OVERWORLD, kind, at(lane, 0.2, 0.5), f'{{{slowly[kind]},Tags:["{tag}{lane}"]}}')
            lanes.append(f'{pair[0]} and a younger {pair[1]} in one gateway')
        seen.update(world.follow(lanes, 6, pairs=True))
    return seen


def at_gateways(world, slowly, fast, at):
    """What a shot does on its way through a gateway and as it hits behind it, and who a gateway takes."""
    def there(command):
        return any('Test passed' in line for line in world(f'execute in {OVERWORLD} {command}'))

    def block(lane, dy, dz):
        x, y, z = spot(lane, GATEWAY)
        return f'{x} {y + dy} {z + dz}'

    def exit_block(lane, dx=0, dy=0):
        x, y, z = spot(lane, GATEWAY_EXIT)
        return f'{x + dx} {y + dy} {z}'

    seen = {}
    shots = {kind: nbt for kind, nbt in IMPACTS.items() if kind in slowly}
    for kinds in groups(shots):
        # A husk behind the gateway and one at its exit.
        world.gateways(len(kinds))
        for lane, kind in enumerate(kinds):
            world.summon(OVERWORLD, 'husk', at(lane, -1.0, 1.6), HUSK % f'h{lane}')
            x, y, z = spot(lane, GATEWAY_EXIT)
            world.summon(OVERWORLD, 'husk', (x + 2.0, y, z + 0.5), HUSK % f'e{lane}')
            nbt = f'{{{shots[kind]}Motion:[0.0d,0.0d,2.6d],Tags:["t{lane}"]}}'
            world.summon(OVERWORLD, kind, at(lane, 0.3, -1.0), nbt)
        world.step(2)
        husks = world.read([f'{tag}{lane}' for lane in range(len(kinds)) for tag in 'he'])
        for lane, kind in enumerate(kinds):
            x, y, z = spot(lane, GATEWAY_EXIT)
            near = 'run execute if entity @e[type=area_effect_cloud,distance=..4]'
            seen[f'{kind} hits a husk behind a gateway'] = [dict(
                behind=husks[f'h{lane}'] and husks[f'h{lane}']['Health'],
                at_exit=husks[f'e{lane}'] and husks[f'e{lane}']['Health'],
                cloud_at_exit=there(f'positioned {x} {y} {z} {near}'),
                cloud_behind=there(f'positioned {block(lane, 0, 1)} {near}'))]
        world('kill @e[type=area_effect_cloud]')
        world.clear()
    charges = [kind for kind in ('wind_charge', 'breeze_wind_charge') if kind in slowly]
    if charges:
        world.gateways(len(charges))
        doors = [(block(lane, -1, 2), exit_block(lane, 1, -1)) for lane in range(len(charges))]
        for lane, kind in enumerate(charges):
            for door in doors[lane]:
                world(f'execute in {OVERWORLD} run setblock {door} oak_trapdoor')
            world.summon(OVERWORLD, 'husk', at(lane, -1.0, 1.6), HUSK % f'h{lane}')
            nbt = f'{{acceleration_power:0.0d,Motion:[0.0d,0.0d,2.6d],Tags:["t{lane}"]}}'
            world.summon(OVERWORLD, kind, at(lane, 0.3, -1.0), nbt)
        world.step()
        for lane, kind in enumerate(charges):
            seen[f'{kind} hits a husk behind a gateway, trapdoors at both ends'] = [
                {name: there(f'if block {door} oak_trapdoor[open=true]')
                 for name, door in zip(('open_behind', 'open_at_exit'), doors[lane], strict=True)}]
            for door in doors[lane]:
                world(f'execute in {OVERWORLD} run setblock {door} air')
        world.clear()
    if 'arrow' in fast:
        world.gateways(2)
        lanes = []
        for lane, speed in enumerate((2.6, 3.5)):
            world.summon(OVERWORLD, 'husk', at(lane, -1.0, 1.6), HUSK % f'h{lane}')
            nbt = f'{{NoGravity:1b,PierceLevel:1b,Motion:[0.0d,0.0d,{speed}d],Tags:["t{lane}"]}}'
            world.summon(OVERWORLD, 'arrow', at(lane, 0.3, -1.0), nbt)
            lanes.append(f'piercing arrow at {speed} blocks a tick through a gateway and a husk behind it')
        # Horizon ends a piercing arrow's tick at what it hit, also without a gateway: not where it is, but that it stays.
        for name, ticks in world.follow(lanes, 3).items():
            seen[name] = [dict(husk=tick['husk'], height=tick['entity'] and tick['entity']['Pos'][1]) for tick in ticks]
    riders = [kind for kind in ('ender_pearl', 'snowball', 'egg', 'experience_bottle', 'splash_potion', 'arrow',
                                'trident', 'small_fireball') if kind in slowly]
    if riders:
        world.gateways(len(riders))
        for lane, kind in enumerate(riders):
            rider = f'{{id:"minecraft:{kind}",NoGravity:1b,Tags:["t{lane}"]}}'
            world.summon(OVERWORLD, 'block_display', at(lane, 0.3, 0.5), f'{{Passengers:[{rider}]}}')
        # One that got off ticks again at once on Mojang's server, so its cooldown is one lower there.
        for name, ticks in world.follow([f'{kind} riding in a gateway' for kind in riders], 3).items():
            seen[name] = [dict(pos=tick['entity'] and tick['entity']['Pos']) for tick in ticks]
    for kinds in groups(kind for kind in slowly if kind not in ('marker', 'block_display', 'villager')):
        world.gateways(len(kinds))
        for lane, kind in enumerate(kinds):
            nbt = f'{{{slowly[kind]},PortalCooldown:3,Tags:["t{lane}"]}}'
            world.summon(OVERWORLD, kind, at(lane, 0.2, 0.5), nbt)
        seen.update(world.follow([f'{kind} with a portal cooldown in a gateway' for kind in kinds], 4))
    wired = [kind for kind in ('arrow', 'snowball', 'trident') if kind in fast]
    if wired:
        world.gateways(len(wired), 'obsidian')
        for lane, kind in enumerate(wired):
            for wire in (block(lane, 0, -1), exit_block(lane)):
                world(f'execute in {OVERWORLD} run setblock {wire} tripwire')
            nbt = f'{{NoGravity:1b,Motion:[0.0d,0.0d,2.9d],Tags:["t{lane}"]}}'
            world.summon(OVERWORLD, kind, at(lane, 0.05, -1.3), nbt)
        world.step()
        for lane, kind in enumerate(wired):
            seen[f'{kind} over a tripwire into a gateway, a wall behind'] = [
                {name: there(f'if block {wire} tripwire[powered=true]')
                 for name, wire in (('powered', block(lane, 0, -1)), ('powered_at_exit', exit_block(lane)))}]
            for wire in (block(lane, 0, -1), exit_block(lane)):
                world(f'execute in {OVERWORLD} run setblock {wire} air')
        world.clear()
    pairs = [pair for pair in (('arrow', 'arrow'), ('tnt', 'arrow'), ('arrow', 'snowball'), ('trident', 'snowball'),
                               ('chicken', 'trident')) if all(kind in slowly for kind in pair)]
    if pairs:
        world.gateways(len(pairs), 'obsidian')
        for lane, pair in enumerate(pairs):
            for tag, kind, dx in zip('th', pair, (-0.35, 0.35), strict=True):
                x, y, z = at(lane, 0.3, -1.0 if kind in fast else 0.5)
                nbt = 'NoGravity:1b,Motion:[0.0d,0.0d,2.6d]' if kind in fast else slowly[kind]
                world.summon(OVERWORLD, kind, (x + dx, y, z), f'{{{nbt},Tags:["{tag}{lane}"]}}')
        names = [f'{a} and a younger {b} at one gateway, a wall behind' for a, b in pairs]
        seen.update(world.follow(names, 4, pairs=True))
    if 'falling_block' in slowly:
        world.gateways(2)
        sand = 'NoGravity:1b,BlockState:{Name:"minecraft:sand"}'
        world.summon(OVERWORLD, 'falling_block', at(0, 0.2, 0.5), f'{{{sand},Time:1,PortalCooldown:1,Tags:["t0"]}}')
        world.summon(OVERWORLD, 'falling_block', at(1, 0.2, 0.5), f'{{{sand},Time:600,Tags:["t1"]}}')
        x, y, z = spot(1, GATEWAY_EXIT)
        world.step()
        seen['falling_block that times out in a gateway'] = [
            dict(item_at_exit=there(f'positioned {x} {y} {z} if entity @e[type=item,distance=..3]'))]
        seen.update(world.follow(['falling_block with a portal cooldown of 1 in a gateway'], 3))
        world.gateways(1)
        world(f'execute in {OVERWORLD} run setblock {block(0, 1, 0)} tripwire')
        nbt = '{BlockState:{Name:"minecraft:sand"},Time:1,Motion:[0.0d,-2.0d,0.0d],Tags:["t0"]}'
        world.summon(OVERWORLD, 'falling_block', at(0, 2.1, 0.5), nbt)
        world.step()
        seen['falling_block through a tripwire into a gateway'] = [
            dict(powered=there(f'if block {block(0, 1, 0)} tripwire[powered=true]'))]
        seen.update(world.follow(['falling_block after a tripwire and a gateway'], 2))
        world(f'execute in {OVERWORLD} run setblock {block(0, 1, 0)} air')
    edge = [kind for kind in ('arrow', 'snowball', 'trident', 'ender_pearl') if kind in fast]
    if edge:
        # Each corner is at a chunk border, and the chunks before it do not tick.
        world.front_row('remove')
        for lane, kind in enumerate(edge):
            x, y, z = CORNER[OVERWORLD](lane)
            world(f'execute in {OVERWORLD} run setblock {x + 4} {y + 1} {z} '
                  f'end_gateway{{Age:300L,ExactTeleport:1b,exit_portal:[I;{x + 5},{y + 9},{z + 5}]}}')
            nbt = f'{{NoGravity:1b,Motion:[0.0d,0.0d,-2.6d],Tags:["t{lane}"]}}'
            world.summon(OVERWORLD, kind, (x + 4.5, y + 1.3, z + 1.5), nbt)
        seen.update(world.follow([f'{kind} through a gateway, out of the chunks that tick' for kind in edge], 3))
        for lane in range(len(edge)):
            x, y, z = CORNER[OVERWORLD](lane)
            world(f'execute in {OVERWORLD} run setblock {x + 4} {y + 1} {z} air')
        world.front_row('add')
    return seen


def same(a, b):
    if isinstance(a, dict) and isinstance(b, dict):
        return a.keys() == b.keys() and all(same(a[k], b[k]) for k in a)
    if isinstance(a, list) and isinstance(b, list):
        return len(a) == len(b) and all(map(same, a, b))
    if isinstance(a, float) and isinstance(b, float):
        return abs(a - b) <= 1e-6
    return a == b


def main():
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument('--binary', type=Path, help='prebuilt Horizon server (otherwise build fast)')
    parser.add_argument('--out', type=Path, default=lab.LOCAL / 'portal-entities-parity')
    parser.add_argument('--only', type=lambda kinds: kinds.split(','), help='just these kinds of entity')
    args = parser.parse_args()
    if unknown := set(args.only or ()) - {*SLOWLY, *FAST}:
        parser.error(f'no such kinds of entity here: {", ".join(sorted(unknown))}')
    lock, jars, libraries = base.verify_artifacts()
    if args.binary:
        binary = args.binary.resolve(strict=True)
    else:
        subprocess.run(fast_bins.command('horizon-client'), cwd=lab.ROOT, check=True)
        metadata = json.loads(subprocess.check_output(
            ['cargo', 'metadata', '--no-deps', '--format-version', '1'], cwd=lab.ROOT, text=True))
        binary = Path(metadata['target_directory']) / 'fast' / (
            'horizon-client.exe' if os.name == 'nt' else 'horizon-client')
    out = args.out.resolve()
    out.mkdir(parents=True, exist_ok=True)
    classpath = os.pathsep.join(map(str, [jars['server'], *libraries]))
    commands = {'vanilla': ['java', '-Xmx2g', '-cp', classpath, 'net.minecraft.server.Main', 'nogui'],
                'horizon': [binary, '--resources', lab.RESOURCES.resolve(), '--dedicated', '--nogui']}
    with ThreadPoolExecutor() as sides:
        running = {label: sides.submit(run, command, out, label, args.only) for label, command in commands.items()}
        results = {label: side.result() for label, side in running.items()}
    failures = []
    for name, vanilla in results['vanilla'].items():
        ticks = zip(vanilla, results['horizon'][name], strict=True)
        failures += [dict(entity=name, tick=tick, vanilla=v, horizon=h)
                     for tick, (v, h) in enumerate(ticks, 1) if not same(v, h)]
    lab.write_json(out / 'report.json', {'schema': 1, 'minecraft': lock['minecraft']['version'], 'results': results,
                                         'failures': failures})
    for failure in failures:
        print(json.dumps(failure), flush=True)
    differ = {failure['entity'] for failure in failures}
    count = len(results['vanilla'])
    assert not failures, f'{len(differ)} of {count} trips differ; see {out}'
    print(f'{count} trips are the same on both servers, tick by tick')


if __name__ == '__main__':
    main()
