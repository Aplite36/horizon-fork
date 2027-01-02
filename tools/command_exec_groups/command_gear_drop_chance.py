"""The drop chance of a saddle or body armour, by who put it on."""
import uuid

GROUP = 'command gear drop chance'

AT = '6.5 210 6.5'
SADDLE, BODY = ('saddle', 'saddle'), ('body', 'armor.body')
# (mob, its summon NBT, the slot, the item, whether a player's click puts it on)
WORN = [
    ('pig', '', SADDLE, 'saddle', True),
    ('strider', '', SADDLE, 'saddle', True),
    ('horse', 'Tame:1b,', SADDLE, 'saddle', True),
    ('horse', 'Tame:1b,', BODY, 'golden_horse_armor', True),
    ('zombie_horse', 'Tame:1b,', SADDLE, 'saddle', False),
    ('camel', '', SADDLE, 'saddle', False),
    ('donkey', 'Tame:1b,', SADDLE, 'saddle', False),
    ('nautilus', 'Owner:[I;1,2,3,4],', SADDLE, 'saddle', False),
    ('nautilus', 'Owner:[I;1,2,3,4],', BODY, 'golden_nautilus_armor', False),
    ('llama', 'Tame:1b,', BODY, 'red_carpet', True),
    ('trader_llama', 'Tame:1b,', BODY, 'red_carpet', True),
    ('happy_ghast', '', BODY, 'red_harness', True),
    ('wolf', '', BODY, 'wolf_armor', False),
    ('sulfur_cube', 'Size:1,', BODY, 'stone', False),
]


def cases(cmd, setup):
    """`DropChances.byEquipment` answers 0.085 for a slot nobody set, also the saddle and the body: gear of a command
    does not drop without a player's kill. `Mob.setGuaranteedDrop` stores 2.0 for what a player puts on, and that
    stays when a command changes the item."""
    ops = setup('/tick unfreeze', '/gamerule mob_drops true', '/gamemode survival @s', '/clear @s',
                '/fill 2 209 2 14 218 14 air', '/fill 2 209 2 14 209 14 stone', '/tp @s 6.5 210 8.5 180 0')
    number = 0

    def summon(kind, nbt):
        nonlocal number
        number += 1
        ops.extend([{'op': 'sync_randoms', 'uniquifier': 33115 + number, 'entity_id': 33_115_000 + 100 * number,
                     'level_seed': 33115 + number},
                    cmd(f'/summon {kind} {AT} {{UUID:[I;{0x33115},0,0,{number}],NoAI:1b,NoGravity:1b,{nbt}}}',
                        expect_result=1)])
        return str(uuid.UUID(int=(0x33115 << 96) | number))

    def die(mob, item, damage='generic_kill'):
        ops.extend([cmd(f'/data get entity {mob} drop_chances'), cmd(f'/damage {mob} 2000 {damage}'),
                    {'op': 'tick', 'n': 1},
                    cmd(f'/execute if entity @e[type=item,nbt={{Item:{{id:"minecraft:{item}"}}}}]'),
                    *setup('/kill @e[type=!player]', '/kill @e[type=!player]')])

    for kind, nbt, (slot, command_slot), item, clicked in WORN:
        gear = f'equipment:{{{slot}:{{id:"{item}",count:1}}}},'
        replace = f'/item replace entity {{}} {command_slot} with {item}'
        die(summon(kind, nbt + gear), item)
        die(summon(kind, f'{nbt}{gear}drop_chances:{{{slot}:2f}},'), item)
        mob = summon(kind, nbt)
        ops.append(cmd(replace.format(mob)))
        die(mob, item)
        if clicked:
            mob = summon(kind, nbt)
            ops.extend(setup(f'/item replace entity @s weapon.mainhand with {item}'))
            ops.append({'op': 'mob_interact', 'uuid': mob})
            ops.append(cmd(replace.format(mob)))
            ops.extend(setup('/clear @s'))
            die(mob, item)
    # A player's kill rolls the 8.5%.
    for _ in range(40):
        die(summon('pig', 'equipment:{saddle:{id:"saddle",count:1}},'), 'saddle', 'player_attack by @s')
    return ops + setup('/gamerule mob_drops false', '/gamemode creative @s', '/clear @s',
                       '/fill 2 209 2 14 218 14 air', '/tp @s 8.5 230 8.5 0 0') + [{'op': 'settle'}, {'op': 'tick', 'n': 2}]
