# Patrician 3 Cheats

I wanted to learn some reverse engineering, game hacking and Rust at the same time. This is the result of a few evenings trying to build some cheats for the game Patrician III.

> **Disclaimer:** This tool directly modifies the game's process memory: use it only in single-player, entirely at your own risk, as it may corrupt your save games. This project was entirely made for educational purpose-only and it should never be used to distrupt other people's game.

Also notice that, since Patrician III does not come with any anti-cheat protection, just attaching CheatEngine to the process and changing the current player's balance is far more effective that anything this cheat may provide. The interesting part is the learning process ;)

The cheats provide the ability to:
- Read and modify the amount of goods for any city.
- List all the boats in the game and teletransport them.
- Invoke the functions that buys and sells goods from a boat to a city.
- And the best one: tell a boat to automatically perform the best possible trade by teletransporting between cities in a loop. This effectively makes a single boat extract all the possible profit that can be made by trading between every city.


## Usage

Make sure Patrician III is running, then invoke the executable with a subcommand. City and good IDs are numeric (see `CityId`/`GoodsId` in `src/game.rs`).

```sh
# Read
patrician3_cheat get city 0                     # dump every good's stock for city 0
patrician3_cheat get market 0                    # dump stock + buy/sell prices for city 0
patrician3_cheat get stock 0 4                   # read the stock of good 4 in city 0
patrician3_cheat get buy-price 0 4 100           # buy price for 100 (display) units of good 4 in city 0
patrician3_cheat get boats-auto                  # list all boats

# Write
patrician3_cheat set stock 0 4 5000              # set good 4's stock in city 0 to 5000
patrician3_cheat set stock-all 0 5000            # set every good's stock in city 0 to 5000
patrician3_cheat set boat-city 2 0               # teleport boat 2 to city 0

# Actions
patrician3_cheat buy 2 0 4 100                   # boat 2 buys 100 units of good 4 at city 0
patrician3_cheat sell 2 1 4 100                  # boat 2 sells 100 units of good 4 at city 1
patrician3_cheat auto-trade 2 1                # boat 2 executes the single best trade found, with trades of 1 unit of goods 
patrician3_cheat auto-trade-loop 2 1 300       # same, repeated for 300 seconds
```

Run `patrician3_cheat --help` (or `<subcommand> --help`) at any time for the full, current list of commands and arguments.

## Reversing notes

The trading logic boat <-> city appears to be handled by two functions:
- `FUN_005390b0` handles the sell action to the city.
- `FUN_005391c0` handles the buy action from the city.

Both are called by a huge function `FUN_005374d0`, which appears to contain a very big switch statements. This function likely handles most of the action logic in the game.

The trading logic functions seems to have the same signature where a structure is passed as input.
The structure probably represents an action request and looks something like the following:

```c
struct Struct1 {
    uint32_t action;        // +0x00: likely the type of command (sell = 0x1, buy = 0x2...)
    int32_t  quantity;      // +0x04: goods_quantity (in the internal representation)
    uint16_t goods_id;      // +0x08: goods id
    uint16_t boat_id;       // +0x0a: 0x007a boat id
    uint16_t user_id;       // +0x0c: probably user id
    uint16_t city_id;       // +0x0e: city_id
    // ... Unknown
}; 
```

Note that other functions within the switch statement do not necessarily handle this same structure as input, as shown in the ship-to logic.

By reversing these two functions the following information can be extracted:

### Goods multiplier
The stocks value are handled internally as a quantity that is either a 200x or 2000x the displayed value. This is likely required to have different goods have a different size on the boats. The value at `DAT_00680dc4` contains the pointer to a structure in memory which specifies what is the multiplier for each stock. The game logic is something like this:

```c
if ((*DAT_00680dc4)[goods_id] == 0) {
    // The multiplier is 2000
} else {
    // The multiplier is 200
}
```

### Stocks in a city
`DAT_00811128` likely contains the maximum number of currently available cities.

The number of stocks in a city is specified in an internal array structure for which `DAT_00811180` holds the base address each item in the array has a stride of 0x9f8. The stock values array starts at offset 0x4 for each city. The game access the city stock values with the following computation:

`*DAT_00811180 + (0x9f8 * city_id) + 4 + (4 * goods_id)`

By combining this information with the goods multiplier, the Rust cheat can access the values of all the stocks in each city and compute the actual display value.

### Stock prices
The value of each stock is computed using a complicated algorithm which is probably not worth reversing. There are two functions that can be invoked to computed the buying and selling price based on the city, goods_id and quantity:

- `FUN_00530080` computes the buy price.
- `FUN_0052fe20` computes the sell price.

They both have the same signature as:

`__stdcall(goods_id, city_id, quantity) -> price`

The second one also requires ECX to be set to 0x00811050, otherwise it crashes.

The price computation involves some limit parameters array that are located in the same array that holds stock values:

`*DAT_00811180 + (0x9f8 * city_id) + 0x4f0 + (0x10 * goods_id)`

0x10 means there are probably 4 limits for each stock and every city has its own limits.

By reading into these function it was also discovered that the offset `*DAT_00811180 + (0x9f8 * city_id) + 0x76c` should hold the value 0x100. This is probably a flag of some kind.

Instead of reversing each of these function the Rust cheat allocates a small stub in the target process which invokes the these functions passing the appropriate parameters. To get a complete snapshot of all stocks and prices of a city requires around 40 calls, which is not really efficient but it works.




### Boats
The structure field at +0xa appears to be the boat id.

The information about the boat is storead at the location:

`*DAT_0081041c + (0x180 * boat_id))`

The value at 0x39 is checked against the current city in `FUN_005391c0` and this reflects the id of the city at which the boat is located.
`*(*DAT_0081041c + (0x180 * boat_id))[0x39]` == current city_id?

`FUN_00532010` seems to be used to **grab the current balance pointer**. It takes as input `DAT_00811118` and the byte pointer at the beginning of the boat structure as parameters:

```asm
xor edx, edx;
mov ecx, DAT_00811118;
mov dl, byte ptr[edi]; Where edi is the pointer to the structure
push edx;
call FUN_00532010;
```

Reversing this function shows that the current balance is found at:

`*(DAT_00811118 + 0x78) + (0x650 * index)`

It may be possible that the byte at the beginning of the context structure actually reference the player id. Changing it on the stack when a buy operation is in progress seems to cause someone else account to pay for the stock.

Also the name of the current selected boat appears at the structure + 0x160.
`*DAT_0081041c + (0x180 * boat_id)) + 0x160`

```c
struct Boat? {
    uint8_t player_id; // +0x0 Probably the owner
    // ...
    uint8_t current_city; // +0x39 Current city the boat is in
    // ...
    char boat_name[]; // +0x160
    // ...
}
```

Changing the byte owner on the boat structure appear to put the game in a weird state. The boat belongs to the new user with the player_id, but the map does not match this state:
1. The user cannot get in a in a city even if the boat is there.
2. The boat is not shown anywhere on the map.
3. If the user is able to get in the city, it can effectively control the boat (and can even trade with it).


