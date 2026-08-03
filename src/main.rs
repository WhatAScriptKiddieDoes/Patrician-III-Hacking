use clap::{Parser, Subcommand};
use patrician3_cheat::game::{CityId, GameMemory, GoodsId};
use std::time::{Duration, Instant};

/// How often (in executed trades) to do a full market rescan instead of
/// just refreshing the two cities touched by the last trade.
const RESCAN_EVERY_N_TRADES: u32 = 48;

const PROCESS_NAME: &str = "Patrician3.exe"; // <-- confirm exact name in Task Manager -> Details

#[derive(Parser)]
#[command(name = "patrician3_cheat", about = "Cheats for Patrician III")]
struct Cli {
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    /// Read values from the game
    Get {
        #[command(subcommand)]
        target: GetTarget,
    },
    /// Write values into the game
    Set {
        #[command(subcommand)]
        target: SetTarget,
    },
    /// Buy goods at a city with a boat (boat must already be there)
    Buy {
        boat_id: u32,
        #[arg(value_parser = parse_city_arg)]
        city_id: CityId,
        #[arg(value_parser = parse_good_arg)]
        good: GoodsId,
        quantity: i32,
    },
    /// Sell goods at a city with a boat (boat must already be there)
    Sell {
        boat_id: u32,
        #[arg(value_parser = parse_city_arg)]
        city_id: CityId,
        #[arg(value_parser = parse_good_arg)]
        good: GoodsId,
        quantity: i32,
    },
    /// Scan all goods across all cities, execute the single most profitable
    /// trade found, then exit. Run it again to do another one.
    AutoTrade { boat_id: u32, max_quantity: i32 },
    /// Same as auto-trade, but keeps trading for duration_secs seconds,
    /// doing a full rescan every RESCAN_EVERY_N_TRADES trades.
    AutoTradeLoop {
        boat_id: u32,
        max_quantity: i32,
        duration_secs: u64,
    },
}

#[derive(Subcommand)]
enum GetTarget {
    /// Dump every good's stock for a city
    City {
        #[arg(value_parser = parse_city_arg)]
        city_id: CityId,
    },
    /// Show stock, buy price and sell price for every good in a city
    Market {
        #[arg(value_parser = parse_city_arg)]
        city_id: CityId,
    },
    /// Read a single good's stock in a city
    Stock {
        #[arg(value_parser = parse_city_arg)]
        city_id: CityId,
        #[arg(value_parser = parse_good_arg)]
        good: GoodsId,
    },
    /// Buy price for a quantity of a good (display units)
    BuyPrice {
        #[arg(value_parser = parse_city_arg)]
        city_id: CityId,
        #[arg(value_parser = parse_good_arg)]
        good: GoodsId,
        quantity: i32,
    },
    /// Buy price for a quantity of a good (internal units)
    BuyPriceRaw {
        #[arg(value_parser = parse_city_arg)]
        city_id: CityId,
        #[arg(value_parser = parse_good_arg)]
        good: GoodsId,
        quantity: i32,
    },
    /// Sell price for a quantity of a good (display units) - sell-side semantics unconfirmed
    SellPrice {
        #[arg(value_parser = parse_city_arg)]
        city_id: CityId,
        #[arg(value_parser = parse_good_arg)]
        good: GoodsId,
        quantity: i32,
    },
    /// Sell price for a quantity of a good (internal units) - sell-side semantics unconfirmed
    SellPriceRaw {
        #[arg(value_parser = parse_city_arg)]
        city_id: CityId,
        #[arg(value_parser = parse_good_arg)]
        good: GoodsId,
        quantity: i32,
    },
    /// List boats 0..max_boats
    Boats { max_boats: u32 },
    /// List all boats, using the game's own boat count
    BoatsAuto,
}

#[derive(Subcommand)]
enum SetTarget {
    /// Set a single good's stock in a city
    Stock {
        #[arg(value_parser = parse_city_arg)]
        city_id: CityId,
        #[arg(value_parser = parse_good_arg)]
        good: GoodsId,
        value: i32,
    },
    /// Set every good's stock in a city to the same value
    StockAll {
        #[arg(value_parser = parse_city_arg)]
        city_id: CityId,
        value: i32,
    },
    /// Teleport a boat to a city
    BoatCity {
        boat_id: u32,
        #[arg(value_parser = parse_city_arg)]
        city_id: CityId,
    },
    /// Set the player_id of every boat
    AllBoatsPlayerId { player_id: u8 },
}

/// Parse a numeric city_id from the command line into a CityId, with a
/// clear error message if it's out of range instead of a panic.
fn parse_city_arg(s: &str) -> Result<CityId, String> {
    let raw: u8 = s.parse().map_err(|_| format!("'{s}' is not a valid city_id number"))?;
    CityId::try_from(raw).map_err(|_| format!("unknown city_id {raw}"))
}

/// Parse a numeric goods_id from the command line into a GoodsId, with a
/// clear error message if it's out of range instead of a panic.
fn parse_good_arg(s: &str) -> Result<GoodsId, String> {
    let raw: u32 = s.parse().map_err(|_| format!("'{s}' is not a valid good_id number"))?;
    GoodsId::try_from(raw).map_err(|_| format!("unknown good_id {raw}"))
}

fn main() {
    let cli = Cli::parse();

    let mem = match GameMemory::new(PROCESS_NAME) {
        Ok(m) => m,
        Err(e) => {
            eprintln!("Failed to attach: {e}");
            return;
        }
    };
    println!(
        "Attached to pid {} (module base 0x{:08x})",
        mem.proc.pid, mem.proc.module_base
    );

    match cli.command {
        Command::Get { target } => handle_get(&mem, target),
        Command::Set { target } => handle_set(&mem, target),
        Command::Buy { boat_id, city_id, good, quantity } => {
            if mem.boat(boat_id).buy(city_id, good, quantity) {
                println!("bought {quantity} of {good:?} at {city_id:?} for boat {boat_id:#06x}");
            } else {
                println!("remote call failed - see Boat::buy_raw for how to debug this");
            }
        }
        Command::Sell { boat_id, city_id, good, quantity } => {
            if mem.boat(boat_id).sell(city_id, good, quantity) {
                println!("sold {quantity} of {good:?} at {city_id:?} for boat {boat_id:#06x}");
            } else {
                println!("remote call failed - see Boat::sell_raw for how to debug this");
            }
        }
        Command::AutoTrade { boat_id, max_quantity } => auto_trade(&mem, boat_id, max_quantity),
        Command::AutoTradeLoop { boat_id, max_quantity, duration_secs } => {
            auto_trade_loop(&mem, boat_id, max_quantity, duration_secs)
        }
    }
}

fn handle_get(mem: &GameMemory, target: GetTarget) {
    match target {
        GetTarget::City { city_id } => mem.city(city_id).dump(),
        GetTarget::Market { city_id } => mem.city(city_id).dump_market(),
        GetTarget::Stock { city_id, good } => match mem.city(city_id).stock(good) {
            Some(v) => println!("{good:?} in city {city_id:?} = {v}"),
            None => println!("read failed - check city_id and that the game is running"),
        },
        GetTarget::BuyPrice { city_id, good, quantity } => match mem.city(city_id).buy_price(good, quantity) {
            Some(price) => println!("buy price for {quantity} display units of {good:?} in city {city_id:?}: {price}"),
            None => println!("remote call failed - see GameMemory::compute_price for how to debug this"),
        },
        GetTarget::BuyPriceRaw { city_id, good, quantity } => match mem.city(city_id).buy_price_raw(good, quantity) {
            Some(price) => println!("buy price for {quantity} internal units of {good:?} in city {city_id:?}: {price}"),
            None => println!("remote call failed - see GameMemory::compute_price_raw for how to debug this"),
        },
        GetTarget::SellPrice { city_id, good, quantity } => match mem.city(city_id).sell_price(good, quantity) {
            Some(price) => println!("sell price for {quantity} display units of {good:?} in city {city_id:?}: {price}  (NOTE: sell-side semantics unconfirmed)"),
            None => println!("remote call failed - see GameMemory::compute_price for how to debug this"),
        },
        GetTarget::SellPriceRaw { city_id, good, quantity } => match mem.city(city_id).sell_price_raw(good, quantity) {
            Some(price) => println!("sell price for {quantity} internal units of {good:?} in city {city_id:?}: {price}  (NOTE: sell-side semantics unconfirmed)"),
            None => println!("remote call failed - see GameMemory::compute_price_raw for how to debug this"),
        },
        GetTarget::Boats { max_boats } => mem.dump_all_boats(max_boats),
        GetTarget::BoatsAuto => mem.dump_all_boats_auto(),
    }
}

fn handle_set(mem: &GameMemory, target: SetTarget) {
    match target {
        SetTarget::Stock { city_id, good, value } => {
            if mem.city(city_id).set_stock(good, value) {
                println!("set {good:?} in city {city_id:?} = {value}");
            } else {
                println!("write failed");
            }
        }
        SetTarget::StockAll { city_id, value } => {
            let failures = mem.city(city_id).set_all_stocks(value);
            if failures.is_empty() {
                println!("set every good in city {city_id:?} to {value}");
            } else {
                println!("failed to set: {failures:?}");
            }
        }
        SetTarget::BoatCity { boat_id, city_id } => {
            if mem.set_boat_city(boat_id, city_id) {
                println!("boat {boat_id:#06x} current_city set to {city_id:?}");
            } else {
                println!("write failed");
            }
        }
        SetTarget::AllBoatsPlayerId { player_id } => {
            let failures = mem.set_all_boats_player_id(player_id);
            if failures.is_empty() {
                println!("set every boat player_id {player_id}");
            } else {
                println!("failed to set: {failures:?}");
            }
        }
    }
}

fn auto_trade(mem: &GameMemory, boat_id: u32, max_quantity: i32) {
    let goods: Vec<GoodsId> = GoodsId::all().collect();
    println!("scanning all {} goods across all cities...", goods.len());
    let mut entries = mem.market_snapshot(&goods, max_quantity);
    println!("scan complete: {} (city, good) entries read", entries.len());

    match mem.execute_best_trade(boat_id, &mut entries, max_quantity) {
        Some(trade) => println!(
            "traded {} {:?}: bought at {:?} for {}, sold at {:?} for {} (profit {})",
            trade.quantity, trade.good, trade.buy_city, trade.buy_price,
            trade.sell_city, trade.sell_price, trade.profit
        ),
        None => println!("no profitable trade found, or the trade failed partway through"),
    }
}

fn auto_trade_loop(mem: &GameMemory, boat_id: u32, max_quantity: i32, duration_secs: u64) {
    let goods: Vec<GoodsId> = GoodsId::all().collect();
    println!("scanning all {} goods across all cities...", goods.len());
    let mut entries = mem.market_snapshot(&goods, max_quantity);
    println!("scan complete: {} (city, good) entries read", entries.len());

    let deadline = Instant::now() + Duration::from_secs(duration_secs);
    let mut trade_count: u32 = 0;

    while Instant::now() < deadline {
        match mem.execute_best_trade(boat_id, &mut entries, max_quantity) {
            Some(trade) => {
                trade_count += 1;
                println!(
                    "[{trade_count}] traded {} {:?}: bought at {:?} for {}, sold at {:?} for {} (profit {})",
                    trade.quantity, trade.good, trade.buy_city, trade.buy_price,
                    trade.sell_city, trade.sell_price, trade.profit
                );

                if trade_count % RESCAN_EVERY_N_TRADES == 0 {
                    println!("rescanning full market...");
                    entries = mem.market_snapshot(&goods, max_quantity);
                }
            }
            None => {
                println!("no profitable trade right now, rescanning...");
                entries = mem.market_snapshot(&goods, max_quantity);
                std::thread::sleep(Duration::from_secs(1));
            }
        }
    }

    println!("done: {trade_count} trades executed in {duration_secs}s");
}
