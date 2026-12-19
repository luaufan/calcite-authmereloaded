execute if score #armed align matches 1 store result score #now align run time query gametime
execute if score #armed align matches 1 run scoreboard players operation #now align %= #twenty align
execute if score #armed align matches 1 if score #now align matches 0 run tick freeze
execute if score #armed align matches 1 if score #now align matches 0 run scoreboard players set #armed align 0
