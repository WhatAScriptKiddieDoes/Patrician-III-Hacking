use crate::process::ProcessHandle;
use num_enum::TryFromPrimitive;
use std::mem::size_of;
use windows_sys::Win32::System::Memory::PAGE_EXECUTE_READWRITE;

// Patrician3.exe is not compiled with ASLR, so Ghidra addresses map 1:1
// We compute the rebase just in case, on another game this function may come in handy ;) 
pub const GHIDRA_IMAGE_BASE: usize = 0x0040_0000;
pub fn real_addr(module_base: usize, ghidra_static_addr: usize) -> usize {
    let rva = ghidra_static_addr - GHIDRA_IMAGE_BASE;
    module_base + rva
}

// ---------------------------------------------------------------------
// Cities
// ---------------------------------------------------------------------

pub const CITIES_ARRAY_PTR_STATIC: usize = 0x0081_1180;
pub const CITY_ROW_STRIDE: usize = 0x9F8;
pub const CITY_STOCK_ARRAY_OFFSET: usize = 0x4;
pub const CITY_MAX_NUMER: u32 = 0x18;

#[repr(u8)]
#[derive(Copy, Clone, Debug, PartialEq, Eq, TryFromPrimitive)]
pub enum CityId {
    Edimborough = 0x0,
    Scarborough = 0x1,
    London = 0x2,
    Bruges = 0x3,
    Groningen = 0x4,
    Cologne = 0x5,
    Bremem = 0x6,
    Ripen = 0x7,
    Hamburg = 0x8,
    Lubeck = 0x9,
    Rostock = 0xa,
    Bergen = 0xb,
    Oslo = 0xc,
    Aalborg = 0xd,
    Malmo = 0xe,
    Stockholm = 0xf,
    Visby = 0x10,
    Stettin = 0x11,
    Gdansk = 0x12,
    Torun = 0x13,
    Riga = 0x14,
    Reval = 0x15,
    Ladoga = 0x16,
    Novgorod = 0x17,
}

impl CityId {
    pub fn all() -> impl Iterator<Item = CityId> {
        (0..CITY_MAX_NUMER as u8).filter_map(|id| CityId::try_from(id).ok())
    }
}


// ---------------------------------------------------------------------
// Goods
// ---------------------------------------------------------------------

pub const GOODS_SLOT_COUNT: usize = 0x14;

#[repr(u32)]
#[derive(Copy, Clone, Debug, PartialEq, Eq, TryFromPrimitive)]
pub enum GoodsId {
    Grain = 0x0,
    Meat = 0x1,
    Fish = 0x2,
    Beer = 0x3,
    Salt = 0x4,
    Honey = 0x5,
    Spices = 0x6,
    Wine = 0x7,
    Cloth = 0x8,
    Skins = 0x9,
    WhaleOil = 0xa,
    Timber = 0xb,
    IronGoods = 0xc,
    Leather = 0xd,
    Wool = 0xe,
    Pitch = 0xf,
    PigIron = 0x10,
    Hemp = 0x11,
    Pottery = 0x12,
    Bricks = 0x13,
}

impl GoodsId {
    pub fn all() -> impl Iterator<Item = GoodsId> {
        (0..GOODS_SLOT_COUNT as u32).filter_map(|id| GoodsId::try_from(id).ok())
    }
}

#[repr(C)]
#[derive(Copy, Clone, Debug)]
pub struct CityStocks {
    pub amounts: [i32; GOODS_SLOT_COUNT],
}

impl CityStocks {
    pub fn get(&self, good: GoodsId) -> i32 {
        self.amounts[good as usize]
    }
}

// ---------------------------------------------------------------------
// Goods catalog (bulk vs. unit multiplier)
// ---------------------------------------------------------------------

// The stock market values shown to the user are backed by a internal
// quantity that is either 200x or 2000x the number displayed.
// This is decided based on the flags set in a structure at offset 0x0068_0dc4

pub const GOODS_MULTIPLIER_STRUCT_OFFSET: usize = 0x0068_0dc4;

pub const UNIT_MULTIPLIER: i32 = 200;
pub const BULK_MULTIPLIER: i32 = 2000;

// One flag byte per good: 0 = bulk (x2000), nonzero = unit (x200)
#[repr(C)]
#[derive(Copy, Clone, Debug)]
struct GoodsMultiplierRaw {
    flags: [i8; GOODS_SLOT_COUNT],
}

pub struct GoodsCatalog {
    is_bulk: [bool; GOODS_SLOT_COUNT],
}

impl GoodsCatalog {
    /// Read the goods multiplier table from memory
    pub fn read_from(proc: &ProcessHandle) -> Result<Self, String> {
        // Get the address and populate GoodsMultiplierRaw
        let addr = real_addr(proc.module_base, GOODS_MULTIPLIER_STRUCT_OFFSET);
        let raw = proc
            .read::<GoodsMultiplierRaw>(addr)
            .ok_or_else(|| format!("Failed to read goods multiplier at {addr:#x}"))?;

        // Populate the GoodsCatalog and return it
        let mut is_bulk = [false; GOODS_SLOT_COUNT];
        for i in 0..GOODS_SLOT_COUNT {
            is_bulk[i] = raw.flags[i] == 0;
        }
        Ok(Self { is_bulk })
    }

    /// Get the multiplier for the particular GoodsId
    pub fn multiplier(&self, good: GoodsId) -> i32 {
        if self.is_bulk[good as usize] {
            BULK_MULTIPLIER
        } else {
            UNIT_MULTIPLIER
        }
    }

    /// Check if a particular GoodsId is a bulk
    pub fn is_bulk(&self, good: GoodsId) -> bool {
        self.is_bulk[good as usize]
    }
}


// ---------------------------------------------------------------------
// Boats
// ---------------------------------------------------------------------

pub const BOATS_ARRAY_PTR_STATIC: usize = 0x0081_041c;
pub const BOAT_ROW_STRIDE: usize = 0x180;
 
pub const BOAT_PLAYER_ID_OFFSET: usize = 0x00;
pub const BOAT_CURRENT_CITY_OFFSET: usize = 0x39;
pub const BOAT_NAME_OFFSET: usize = 0x160;

// Guessed upper bound for the name string read
pub const BOAT_NAME_MAX_LEN: usize = 32;
 
pub const BOAT_COUNT_STATIC: usize = 0x0081_050c; // Must be AND with 0xffff before use


// ---------------------------------------------------------------------
// GameMemory - top-level handle
// ---------------------------------------------------------------------

pub struct GameMemory {
    pub proc: ProcessHandle,    // Low-level process logic
    catalog: GoodsCatalog,      // Goods multiplier catalog
}

impl GameMemory {
    /// Attach to the process and populate the goods catalog
    pub fn new(process_name: &str) -> Result<Self, String> {
        let proc = ProcessHandle::open(process_name)?;
        let catalog = GoodsCatalog::read_from(&proc)?;
        Ok(Self { proc, catalog })
    }

    /// Convert to the correct virtual address
    // (only useful if ASLR is active on the target, which in this case it is not)
    fn real(&self, ghidra_addr: usize) -> usize {
        real_addr(self.proc.module_base, ghidra_addr)
    }

    // Cities

    /// Get a pointer to the cities array base address
    fn cities_array_base(&self) -> Option<usize> {
        let ptr_addr = self.real(CITIES_ARRAY_PTR_STATIC);
        self.proc.read::<u32>(ptr_addr).map(|p| p as usize)
    }

    /// Get a pointer to cities_array[city_id]
    fn city_row_addr(&self, city_id: CityId) -> Option<usize> {
        Some(self.cities_array_base()? + city_id as usize * CITY_ROW_STRIDE)
    }

    /// Create a City structure that reference the city with `city_id`
    pub fn city(&self, city_id: CityId) -> City<'_> {
        City { mem: self, city_id }
    }

    /// Get an Iterator that can be used to walk all cities
    pub fn all_cities(&self) -> impl Iterator<Item = City<'_>> {
        CityId::all().map(move |id| self.city(id))
    }

    /// Get a pointer to the boats array base address
    fn boats_array_base(&self) -> Option<usize> {
        let ptr_addr = self.real(BOATS_ARRAY_PTR_STATIC);
        self.proc.read::<u32>(ptr_addr).map(|p| p as usize)
    }
 
    /// Get a pointer to boats_array[boat_id]
    fn boat_row_addr(&self, boat_id: u32) -> Option<usize> {
        Some(self.boats_array_base()? + boat_id as usize * BOAT_ROW_STRIDE)
    }
 
    /// Create a Boat structure that reference the boat with `boat_id`
    pub fn boat(&self, boat_id: u32) -> Boat<'_> {
        Boat { mem: self, boat_id }
    }

    /// Helper function that sets the boat's current city
    // Useful for tele-transport ;)
    pub fn set_boat_city(&self, boat_id: u32, city_id: CityId) -> bool {
        self.boat(boat_id).set_current_city(city_id)
    }

    pub fn set_boat_player_id(&self, boat_id: u32, player_id: u8) -> bool {
        self.boat(boat_id).set_player_id(player_id)
    }

    pub fn set_all_boats_player_id(&self, player_id: u8) -> Vec<String> {
        let mut failures = Vec::new();
        let count = self.boat_count().unwrap_or(0);
        for boat in self.all_boats(count) {
            if !boat.set_player_id(player_id) {
                failures.push(boat.name().unwrap_or("".to_string()));
            }
        }
        failures
    }
 
    // The boat_id is checked against the value pointed by
    // BOAT_COUNT_STATIC & 0xffff
    // This is probably the size of the boat array
    pub fn boat_count(&self) -> Option<u32> {
        let raw = self.proc.read::<u32>(self.real(BOAT_COUNT_STATIC))?;
        Some(raw & 0xFFFF)
    }
 
    /// Get an Iterator that can be used to walk all boats
    pub fn all_boats(&self, count: u32) -> impl Iterator<Item = Boat<'_>> {
        (0..count).map(move |id| self.boat(id))
    }
 
    /// Prints player_id, current_city and name for boat ids 0..max_boats.
    pub fn dump_all_boats(&self, max_boats: u32) {
        println!("{:<8} {:<10} {:<6} {}", "boat_id", "player_id", "city", "name");
        for boat in self.all_boats(max_boats) {
            let player = boat.player_id().map(|v| format!("{v:#04x}")).unwrap_or("-".into());
            let city = boat.current_city_raw().map(|v| format!("{v:#04x}")).unwrap_or("-".into());
            let name = boat.name().unwrap_or_else(|| "-".into());
            println!("{:<8} {:<10} {:<6} {}", format!("{:#06x}", boat.boat_id), player, city, name);
        }
    }
 
    // Same as dump_all_boats, but uses boat_count() instead of a
    // caller-supplied bound.
    pub fn dump_all_boats_auto(&self) {
        match self.boat_count() {
            Some(count) => self.dump_all_boats(count),
            None => println!("could not read boat count"),
        }
    }
}

// ---------------------------------------------------------------------
// City - a borrowed handle to one city's live data
// ---------------------------------------------------------------------

pub struct City<'a> {
    mem: &'a GameMemory,
    pub city_id: CityId,
}

impl<'a> City<'a> {
    /// Read the current displayed stock value for the `good`
    pub fn stock(&self, good: GoodsId) -> Option<i32> {
        let internal = self.stock_raw(good)?;
        Some(internal / self.mem.catalog.multiplier(good))
    }

    /// Read the current raw stock value for `good`
    pub fn stock_raw(&self, good: GoodsId) -> Option<i32> {
        let row = self.mem.city_row_addr(self.city_id)?;
        let addr = row + CITY_STOCK_ARRAY_OFFSET + good as usize * 4;
        self.mem.proc.read::<i32>(addr)
    }

    /// Set the current displayed stock value for the `good` to `display_value`
    pub fn set_stock(&self, good: GoodsId, display_value: i32) -> bool {
        self.set_stock_raw(good, display_value * self.mem.catalog.multiplier(good))
    }

    /// Set the current raw stock value for the `good` to `internal_value`
    pub fn set_stock_raw(&self, good: GoodsId, internal_value: i32) -> bool {
        let Some(row) = self.mem.city_row_addr(self.city_id) else { return false };
        let addr = row + CITY_STOCK_ARRAY_OFFSET + good as usize * 4;
        self.mem.proc.write::<i32>(addr, internal_value)
    }

    /// Set all the displayed stock values in the city to `display_value`
    pub fn set_all_stocks(&self, display_value: i32) -> Vec<GoodsId> {
        let mut failures = Vec::new();
        for good in GoodsId::all() {
            if !self.set_stock(good, display_value) {
                failures.push(good);
            }
        }
        failures
    }

    /// Get all the stock values in the CityStocks structure
    pub fn all_stocks(&self) -> CityStocks {
        let mut amounts = [0i32; GOODS_SLOT_COUNT];
        for good in GoodsId::all() {
            amounts[good as usize] = self.stock_raw(good).unwrap_or(0);
        }
        CityStocks { amounts }
    }

    /// Dump the entire city's stock value to the screen
    pub fn dump(&self) {
        println!("--- City {:?} ---", self.city_id);
        for good in GoodsId::all() {
            match self.stock(good) {
                Some(display) => println!("  {good:?}: {display}"),
                None => println!("  {good:?}: <read failed>"),
            }
        }
    }

    /// Get buy and sell prices helpers
    
    pub fn buy_price_raw(&self, good: GoodsId, quantity_internal: i32) -> Option<i32> {
        self.mem.compute_price_raw(self.city_id as u32, good,
            quantity_internal, PriceKind::Buy)
    }

    pub fn buy_price(&self, good: GoodsId, quantity_display: i32) -> Option<i32> {
        self.mem.compute_price(self.city_id as u32,
            good, quantity_display, PriceKind::Buy)
    }

    pub fn sell_price_raw(&self, good: GoodsId, quantity_internal: i32) -> Option<i32> {
        self.mem.compute_price_raw(self.city_id as u32, good,
            quantity_internal, PriceKind::Sell)
    }

    pub fn sell_price(&self, good: GoodsId, quantity_display: i32) -> Option<i32> {
        self.mem.compute_price(self.city_id as u32, good, quantity_display, PriceKind::Sell)
    }

    /// Dumps stock, buy price and sell price for every good, at a quantity
    /// of 1 display unit each. Uses one remote call per good per side, so
    /// this is slow-ish (~40 calls) but fine for occasional use.
    pub fn dump_market(&self) {
        println!("--- Market: City {:?} ---", self.city_id);
        println!("{:<10} {:>8} {:>10} {:>10}", "good", "stock", "buy", "sell");
        for good in GoodsId::all() {
            let stock = self.stock(good).map(|v| v.to_string()).unwrap_or("-".into());
            let buy = self.buy_price(good, 1).map(|v| v.to_string()).unwrap_or("-".into());
            let sell = self.sell_price(good, 1).map(|v| v.to_string()).unwrap_or("-".into());
            println!("{:<10} {:>8} {:>10} {:>10}", format!("{good:?}"), stock, buy, sell);
        }
    }


}


// ---------------------------------------------------------------------
// Boat - a borrowed handle to one boat's live data
// ---------------------------------------------------------------------

pub struct Boat<'a> {
    mem: &'a GameMemory,
    pub boat_id: u32,
}
 
impl<'a> Boat<'a> {
    /// Get the boat address in memory
    fn row_addr(&self) -> Option<usize> {
        self.mem.boat_row_addr(self.boat_id)
    }

    /// Get the boat's owner
    pub fn player_id(&self) -> Option<u8> {
        self.mem.proc.read::<u8>(self.row_addr()? + BOAT_PLAYER_ID_OFFSET)
    }

    pub fn set_player_id(&self, player_id: u8) -> bool {
        let Some(row) = self.row_addr() else { return false };
        self.mem.proc.write::<u8>(row + BOAT_PLAYER_ID_OFFSET, player_id)
    }

    /// Get the boat's current city as a raw byte - may not correspond to a
    /// valid CityId while the boat is at sea / in transit.
    pub fn current_city_raw(&self) -> Option<u8> {
        self.mem.proc.read::<u8>(self.row_addr()? + BOAT_CURRENT_CITY_OFFSET)
    }

    /// Get the boat's current city
    pub fn current_city(&self) -> Option<CityId> {
        CityId::try_from(self.current_city_raw()?).ok()
    }

    /// Overwrites the boat's current-city byte
    pub fn set_current_city_raw(&self, city_id: u8) -> bool {
        let Some(row) = self.row_addr() else { return false };
        self.mem.proc.write::<u8>(row + BOAT_CURRENT_CITY_OFFSET, city_id)
    }

    /// Overwrites the boat's current-city byte
    pub fn set_current_city(&self, city_id: CityId) -> bool {
        self.set_current_city_raw(city_id as u8)
    }

    /// Get the boat name
    pub fn name(&self) -> Option<String> {
        let row = self.row_addr()?;
        let bytes = self.mem.proc.read_bytes(row + BOAT_NAME_OFFSET, BOAT_NAME_MAX_LEN)?;
        let end = bytes.iter().position(|&b| b == 0).unwrap_or(bytes.len());
        Some(String::from_utf8_lossy(&bytes[..end]).into_owned())
    }
 
    pub fn dump(&self) {
        println!("--- Boat {} ---", self.boat_id);
        println!("  player_id: {:?}", self.player_id());
        println!("  current_city: {:?}", self.current_city());
        println!("  name: {:?}", self.name());
    }
}


// ---------------------------------------------------------------------
// Remote function invocation: buy and sell price share the exact same
// __stdcall(goods_id, city_id, quantity) -> price signature at different
// addresses, so one stub builder and one call path serve both.
// ---------------------------------------------------------------------

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum PriceKind {
    // FUN_00530080
    Buy,
    // FUN_0052fe20
    Sell,
}

impl PriceKind {
    fn ghidra_addr(self) -> usize {
        match self {
            PriceKind::Buy => BUY_PRICE_FUNC_STATIC,
            PriceKind::Sell => SELL_PRICE_FUNC_STATIC,
        }
    }
}

pub const BUY_PRICE_FUNC_STATIC: usize = 0x0053_0080;
pub const SELL_PRICE_FUNC_STATIC: usize = 0x0052_fe20;

// ecx must be set to this before the call
pub const PRICE_ECX_ARG_STATIC: usize = 0x0081_1050;


fn build_price_call_stub(target_fn_addr: u32, goods_id: u32,
    city_id: u32, quantity: i32, ecx_arg: u32, result_addr: u32) -> Vec<u8> {
    let q = (quantity as u32).to_le_bytes();
    let c = city_id.to_le_bytes();
    let g = goods_id.to_le_bytes();
    let e = ecx_arg.to_le_bytes();
    let f = target_fn_addr.to_le_bytes();
    let r = result_addr.to_le_bytes();

    vec![
        0x68, q[0], q[1], q[2], q[3], // push imm32 quantity
        0x68, c[0], c[1], c[2], c[3], // push imm32 city_id
        0x68, g[0], g[1], g[2], g[3], // push imm32 goods_id
        0xB9, e[0], e[1], e[2], e[3], // mov ecx, ecx_arg
        0xB8, f[0], f[1], f[2], f[3], // mov eax, target_fn_addr
        0xFF, 0xD0,                   // call eax
        0xA3, r[0], r[1], r[2], r[3], // mov [result_addr], eax
        0xC2, 0x04, 0x00,             // ret 4
    ]
}

impl GameMemory {
    pub fn compute_price(&self, city_id: u32, good: GoodsId,
        quantity_display: i32, kind: PriceKind) -> Option<i32> {
        let multiplier = self.catalog.multiplier(good);
        self.compute_price_raw(city_id, good, quantity_display * multiplier, kind)
    }

    pub fn compute_price_raw(&self, city_id: u32, good: GoodsId,
        quantity_internal: i32, kind: PriceKind) -> Option<i32> {
        let target_fn_addr = self.real(kind.ghidra_addr()) as u32;
        let ecx_arg = self.real(PRICE_ECX_ARG_STATIC) as u32;

        // first 4 bytes = result slot, stub starts right after
        let region = self.proc.alloc(0x100, PAGE_EXECUTE_READWRITE)?;
        let result_addr = region as u32;
        let code_addr = region + 4;

        if !self.proc.write::<i32>(region, 0) {
            self.proc.free(region);
            return None;
        }

        let stub = build_price_call_stub(target_fn_addr, good as u32, city_id,
            quantity_internal, ecx_arg, result_addr);
        if !self.proc.write_bytes(code_addr, &stub) {
            self.proc.free(region);
            return None;
        }

        if !self.proc.run_remote_thread(code_addr, 0, Some(5000)) {
            self.proc.free(region);
            return None;
        }

        let result = self.proc.read::<i32>(region);
        self.proc.free(region);
        result
    }
}

// ---------------------------------------------------------------------
// Remote function invocation: trade actions (buy/sell goods at a city).
//
// Unlike the price functions above, this one takes no stack args at all -
// ECX must point to a TradeRequest struct that has to live somewhere in
// the target process's own memory. So instead of pushing immediates on
// the stack, we write the whole struct into the scratch region right next
// to the call stub and point ECX at that.
//
// Buy and sell share the exact same struct/calling convention, just a
// different target address and `action` value

#[repr(C)]
#[derive(Copy, Clone, Debug)]
struct TradeRequest {
    action: u32,
    quantity: i32,
    goods_id: u16,
    boat_id: u16,
    player_id: u16, // observed set by the game but doesn't appear to be read
    city_id: u16,
}

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum TradeKind {
    // FUN_005391c0
    Buy,
    // FUN_005390b0
    Sell,
}

impl TradeKind {
    fn ghidra_addr(self) -> usize {
        match self {
            TradeKind::Buy => TRADE_BUY_FUNC_STATIC,
            TradeKind::Sell => TRADE_SELL_FUNC_STATIC,
        }
    }

    fn action(self) -> u32 {
        match self {
            TradeKind::Buy => 0x2,
            TradeKind::Sell => 0x1,
        }
    }
}

pub const TRADE_BUY_FUNC_STATIC: usize = 0x0053_91c0;
pub const TRADE_SELL_FUNC_STATIC: usize = 0x0053_90b0;

fn build_trade_call_stub(target_fn_addr: u32, struct_addr: u32) -> Vec<u8> {
    let f = target_fn_addr.to_le_bytes();
    let s = struct_addr.to_le_bytes();

    vec![
        0xB9, s[0], s[1], s[2], s[3], // mov ecx, struct_addr
        0xB8, f[0], f[1], f[2], f[3], // mov eax, target_fn_addr
        0xFF, 0xD0,                   // call eax
        0xC2, 0x04, 0x00,             // ret 4
    ]
}

impl<'a> Boat<'a> {
    /// Perform a trade
    fn trade_raw(&self, kind: TradeKind, city_id: CityId, good:
        GoodsId, quantity_internal: i32) -> bool {
        if self.current_city() != Some(city_id) {
            return false;
        }

        let target_fn_addr = self.mem.real(kind.ghidra_addr()) as u32;

        // Create a trade request structure which needs to be passed as parameter
        let request = TradeRequest {
            action: kind.action(), // buy or sell
            quantity: quantity_internal,
            goods_id: good as u16,
            boat_id: self.boat_id as u16,
            player_id: 0,
            city_id: city_id as u16,
        };

        // Allocate the stup in the remote process
        let Some(region) = self.mem.proc.alloc(0x100, PAGE_EXECUTE_READWRITE)
            else { return false };

        // Copy the input structure at region and the code stub after that
        let struct_addr = region;
        let code_addr = struct_addr + size_of::<TradeRequest>();

        if !self.mem.proc.write::<TradeRequest>(struct_addr, request) {
            self.mem.proc.free(region);
            return false;
        }

        let stub = build_trade_call_stub(target_fn_addr, struct_addr as u32);
        if !self.mem.proc.write_bytes(code_addr, &stub) {
            self.mem.proc.free(region);
            return false;
        }

        // Run the stub
        let ok = self.mem.proc.run_remote_thread(code_addr, 0, Some(5000));
        // Free the remote memory
        self.mem.proc.free(region);
        ok
    }

    /// Buy `quantity_internal` units (internal representation) of `good`.
    pub fn buy_raw(&self, city_id: CityId, good: GoodsId, quantity_internal: i32) -> bool {
        self.trade_raw(TradeKind::Buy, city_id, good, quantity_internal)
    }

    /// Same as `buy_raw`, but `quantity_display` is in the same units shown
    /// in-game (converted to internal units via the goods multiplier).
    pub fn buy(&self, city_id: CityId, good: GoodsId, quantity_display: i32) -> bool {
        let multiplier = self.mem.catalog.multiplier(good);
        self.buy_raw(city_id, good, quantity_display * multiplier)
    }

    /// Sell `quantity_internal` units (internal representation) of `good`.
    pub fn sell_raw(&self, city_id: CityId, good: GoodsId, quantity_internal: i32) -> bool {
        self.trade_raw(TradeKind::Sell, city_id, good, quantity_internal)
    }

    /// Same as `sell_raw`, but `quantity_display` is in the same units shown
    /// in-game (converted to internal units via the goods multiplier).
    pub fn sell(&self, city_id: CityId, good: GoodsId, quantity_display: i32) -> bool {
        let multiplier = self.mem.catalog.multiplier(good);
        self.sell_raw(city_id, good, quantity_display * multiplier)
    }
}

// ---------------------------------------------------------------------
// Arbitrage: scan the market, pick the single most profitable trade, and
// keep the picture up to date without re-scanning everything every time.
// ---------------------------------------------------------------------

/// Stock + prices for one (city, good) pair, all sampled at the same
/// quantity so the prices reflect what a real trade would actually get.
#[derive(Copy, Clone, Debug)]
pub struct MarketEntry {
    pub city_id: CityId,
    pub good: GoodsId,
    pub stock: i32,
    pub buy_price: i32,
    pub sell_price: i32,
}

/// One candidate trade: buy `quantity` of `good` at `buy_city`, sell it at
/// `sell_city`.
#[derive(Copy, Clone, Debug)]
pub struct BestTrade {
    pub good: GoodsId,
    pub buy_city: CityId,
    pub sell_city: CityId,
    pub quantity: i32,
    pub buy_price: i32,
    pub sell_price: i32,
    pub profit: i32,
}

impl GameMemory {
    /// Read stock + buy/sell price for `good` at `city_id`, all sampled at
    /// `quantity` units (display).
    pub fn refresh_entry(&self, city_id: CityId, good: GoodsId,
        quantity: i32) -> Option<MarketEntry> {
        let city = self.city(city_id);
        Some(MarketEntry {
            city_id,
            good,
            stock: city.stock(good)?,
            buy_price: city.buy_price(good, quantity)?,
            sell_price: city.sell_price(good, quantity)?,
        })
    }

    /// Perform a full market scan by calling refresh_entry for every city and every
    /// good in `goods`
    pub fn market_snapshot(&self, goods: &[GoodsId], quantity: i32) -> Vec<MarketEntry> {
        let mut entries = Vec::new();
        // For all cities and for all goods
        for city in self.all_cities() {
            for &good in goods {
                // Refresh the entry for the good
                if let Some(entry) = self.refresh_entry(city.city_id, good, quantity) {
                    entries.push(entry);
                }
            }
        }
        entries
    }

    /// Execute the best trade in `entries` found in entries and
    /// update it in place
    pub fn execute_best_trade(&self, boat_id: u32,
        entries: &mut Vec<MarketEntry>, max_quantity: i32) -> Option<BestTrade> {
        // Find the best available trade
        let trade = find_best_trade(entries, max_quantity)?;
        let boat = self.boat(boat_id);

        // Teleport the boat to the buy city
        if !boat.set_current_city(trade.buy_city) {
            return None;
        }
        // Buy the asset
        if !boat.buy(trade.buy_city, trade.good, trade.quantity) {
            return None;
        }
        
        // Teleport the boat to the sell city
        if !boat.set_current_city(trade.sell_city) {
            return None;
        }
        // Sell the asset
        if !boat.sell(trade.sell_city, trade.good, trade.quantity) {
            return None;
        }

        // Update the `entries` in place
        for city_id in [trade.buy_city, trade.sell_city] {
            let Some(refreshed) = self.refresh_entry(
                city_id, trade.good, max_quantity) else { continue };
            if let Some(existing) = entries.iter_mut().find(
                |e| e.city_id == city_id && e.good == trade.good) {
                *existing = refreshed;
            }
        }

        // Return the trade if any
        Some(trade)
    }
}

/// Search `entries` for the single most profitable (good, buy_city,
/// sell_city) combination: the good's price difference between its
/// cheapest buy city and its best sell city, buying up to `max_quantity`
/// units capped by the buy city's stock. Only considers profit > 0.
pub fn find_best_trade(entries: &[MarketEntry], max_quantity: i32) -> Option<BestTrade> {
    let mut best: Option<BestTrade> = None;

    for buy_entry in entries {
        if buy_entry.stock <= 0 {
            continue;
        }
        let quantity = buy_entry.stock.min(max_quantity);

        for sell_entry in entries {
            if sell_entry.good != buy_entry.good || sell_entry.city_id == buy_entry.city_id {
                continue;
            }

            let profit = sell_entry.sell_price - buy_entry.buy_price;
            if profit <= 0 {
                continue;
            }

            let is_better = match &best {
                Some(current) => profit > current.profit,
                None => true,
            };
            if is_better {
                best = Some(BestTrade {
                    good: buy_entry.good,
                    buy_city: buy_entry.city_id,
                    sell_city: sell_entry.city_id,
                    quantity,
                    buy_price: buy_entry.buy_price,
                    sell_price: sell_entry.sell_price,
                    profit,
                });
            }
        }
    }

    best
}
