execute if score #armed trials matches 1 store result score #now trials run time query gametime
execute if score #armed trials matches 1 run scoreboard players operation #now trials %= #twenty trials
execute if score #armed trials matches 1 if score #now trials matches 0 run tick freeze
execute if score #armed trials matches 1 if score #now trials matches 0 run scoreboard players set #armed trials 0
