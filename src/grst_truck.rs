/// Moduł gry Hard Truck PRL/90 (100% MIT, czysty Rust, zero zewnętrznych zależności):
/// - Garaż z wyborem 6 ciężarówek z lat 1960–1990 (STAR, JELCZ, TATRA, SAAB-SCANIA, MERCEDES, IVECO)
/// - Widok zestawu z góry: mniejsza kabina z 2 kołami + 3x dłuższa przyczepa z kołami bliźniaczymi na ostatniej osi
/// - Wybór 1 z 3 tras oraz 1 z 3 typów ładunku (standardowy, delikatny, ciężki)
/// - Jazda z zarządzaniem paliwem, czasem, stanem zawieszenia, CPN-em, warsztatem i radarami
use crate::grst_gfx::{Canvas, Rect};
use crate::grst_x11::{XK_DOWN, XK_LEFT, XK_RETURN, XK_RIGHT, XK_UP};
use std::fs;
use std::path::Path;

#[derive(Copy, Clone)]
pub struct TruckSpec {
    pub name: &'static str,
    pub year: &'static str,
    pub country: &'static str,
    pub max_speed: i32,
    pub fuel_rate: f32,
    pub armor: i32,      // 1..=5 odporność zawieszenia i kabiny
    pub torque: i32,     // 1..=5 radzenie sobie z ciężkim ładunkiem
    pub price: i32,
    pub bmp_file: &'static str,
}

pub const TRUCKS: [TruckSpec; 6] = [
    TruckSpec {
        name: "STAR 200",
        year: "1975",
        country: "PL",
        max_speed: 85,
        fuel_rate: 0.21,
        armor: 2,
        torque: 2,
        price: 0,
        bmp_file: "assets/trucks/star200.bmp",
    },
    TruckSpec {
        name: "JELCZ 315",
        year: "1968",
        country: "PL",
        max_speed: 80,
        fuel_rate: 0.33,
        armor: 4,
        torque: 4,
        price: 600,
        bmp_file: "assets/trucks/jelcz315.bmp",
    },
    TruckSpec {
        name: "TATRA 815",
        year: "1983",
        country: "CS",
        max_speed: 90,
        fuel_rate: 0.41,
        armor: 5,
        torque: 5,
        price: 1200,
        bmp_file: "assets/trucks/tatra815.bmp",
    },
    TruckSpec {
        name: "SAAB-SCANIA 111",
        year: "1974",
        country: "SE",
        max_speed: 105,
        fuel_rate: 0.27,
        armor: 4,
        torque: 4,
        price: 1850,
        bmp_file: "assets/trucks/saab111.bmp",
    },
    TruckSpec {
        name: "MERCEDES NG 1632",
        year: "1973",
        country: "DE",
        max_speed: 112,
        fuel_rate: 0.26,
        armor: 4,
        torque: 5,
        price: 2500,
        bmp_file: "assets/trucks/mercedes_ng.bmp",
    },
    TruckSpec {
        name: "IVECO TURBOSTAR",
        year: "1984",
        country: "IT",
        max_speed: 125,
        fuel_rate: 0.29,
        armor: 2,
        torque: 4,
        price: 3200,
        bmp_file: "assets/trucks/iveco_ts.bmp",
    },
];

#[derive(Copy, Clone)]
pub struct RouteSpec {
    pub name: &'static str,
    pub desc: &'static str,
    pub distance_km: f32,
    pub time_limit_ticks: i32,
    pub base_reward: i32,
    pub speed_limit: i32,
    pub bump_chance: u32,
    pub gas_chance: u32,
}

pub const ROUTES: [RouteSpec; 3] = [
    RouteSpec {
        name: "1. TRASA KATOWICKA (E75)",
        desc: "Rowny asfalt, czeste CPN-y, spokojny ruch",
        distance_km: 120.0,
        time_limit_ticks: 270,
        base_reward: 450,
        speed_limit: 90,
        bump_chance: 2,
        gas_chance: 4,
    },
    RouteSpec {
        name: "2. PRZELECZ KARPACKA",
        desc: "Dziury i podjazdy - uwazaj na zawieszenie!",
        distance_km: 185.0,
        time_limit_ticks: 360,
        base_reward: 980,
        speed_limit: 80,
        bump_chance: 7,
        gas_chance: 3,
    },
    RouteSpec {
        name: "3. NOCNY TRANSIT E30",
        desc: "Dluga trasa, czeste radary i malo stacji",
        distance_km: 260.0,
        time_limit_ticks: 430,
        base_reward: 1750,
        speed_limit: 100,
        bump_chance: 4,
        gas_chance: 2,
    },
];

#[derive(Copy, Clone)]
pub struct CargoSpec {
    pub name: &'static str,
    pub reward_bonus: i32,
    pub fragile: bool,
    pub heavy: bool,
}

pub const CARGOS: [CargoSpec; 3] = [
    CargoSpec {
        name: "SKRZYNIE / MEBLE",
        reward_bonus: 0,
        fragile: false,
        heavy: false,
    },
    CargoSpec {
        name: "SZKLO / KINESKOPY",
        reward_bonus: 250,
        fragile: true,
        heavy: false,
    },
    CargoSpec {
        name: "STAL / ELEMENTY",
        reward_bonus: 350,
        fragile: false,
        heavy: true,
    },
];

#[derive(Copy, Clone, PartialEq)]
enum GamePhase {
    Garage,
    Driving,
    Summary,
}

#[derive(Copy, Clone, PartialEq)]
enum GarageRow {
    Truck,
    Route,
    Cargo,
}

#[derive(Copy, Clone, PartialEq)]
enum RoadEntityKind {
    Car,
    Bump,
    GasStation,
    Radar,
    ServicePoint,
}

struct RoadEntity {
    lane: i32,
    y: i32,
    kind: RoadEntityKind,
}

pub struct HardTruckGame {
    phase: GamePhase,
    garage_row: GarageRow,
    cash: i32,
    deliveries: u32,
    unlocked: [bool; 6],
    truck_bmps: [Option<Vec<u8>>; 6],
    selected_truck: usize,
    selected_route: usize,
    selected_cargo: usize,

    lane: i32,
    speed: i32,
    fuel: f32,
    hp: i32,
    cargo_hp: i32,
    dist_done: f32,
    ticks_left: i32,
    fines: i32,
    last_msg: String,
    summary_lines: Vec<String>,
    entities: Vec<RoadEntity>,
    road_offset: i32,
    rng: u64,
}

impl HardTruckGame {
    pub fn new() -> Self {
        let truck_bmps = std::array::from_fn(|i| load_bmp_24(Path::new(TRUCKS[i].bmp_file)));
        Self {
            phase: GamePhase::Garage,
            garage_row: GarageRow::Truck,
            cash: 350,
            deliveries: 0,
            unlocked: [true, false, false, false, false, false],
            truck_bmps,
            selected_truck: 0,
            selected_route: 0,
            selected_cargo: 0,
            lane: 1,
            speed: 60,
            fuel: 100.0,
            hp: 100,
            cargo_hp: 100,
            dist_done: 0.0,
            ticks_left: 200,
            fines: 0,
            last_msg: "M/TAB: WYSCIGI/TRUCKS | ENTER: START".to_string(),
            summary_lines: Vec::new(),
            entities: Vec::new(),
            road_offset: 0,
            rng: 0x1989_0604_u64,
        }
    }

    pub fn reset(&mut self) {
        self.phase = GamePhase::Garage;
        self.entities.clear();
        self.last_msg = "POWROT DO GARAZU [M/TAB = WYSCIGI]".to_string();
    }

    fn next_rand(&mut self) -> u32 {
        self.rng = self
            .rng
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        (self.rng >> 32) as u32
    }

    fn start_or_buy(&mut self) {
        let truck = &TRUCKS[self.selected_truck];
        if !self.unlocked[self.selected_truck] {
            if self.cash >= truck.price {
                self.cash -= truck.price;
                self.unlocked[self.selected_truck] = true;
                self.last_msg = format!("KUPIONO: {}! NACISNIJ ENTER ABY RUSZYC", truck.name);
            } else {
                self.last_msg = format!(
                    "BRAKUJE ${} DO ZAKUPU {}",
                    truck.price - self.cash,
                    truck.name
                );
            }
            return;
        }

        let route = &ROUTES[self.selected_route];
        self.phase = GamePhase::Driving;
        self.lane = 1;
        self.speed = 60.min(truck.max_speed);
        self.fuel = 100.0;
        self.hp = 100;
        self.cargo_hp = 100;
        self.dist_done = 0.0;
        self.ticks_left = route.time_limit_ticks;
        self.fines = 0;
        self.entities.clear();
        self.last_msg = "SZEROKIEJ DROGI! CPN/FIX NA PRAWYM PASIE".to_string();
    }

    pub fn handle_key(&mut self, keysym: u64, ch: Option<char>) {
        let low = ch.map(|c| c.to_ascii_lowercase());
        match self.phase {
            GamePhase::Garage => match (keysym, low) {
                (XK_UP, _) | (_, Some('w')) => {
                    self.garage_row = match self.garage_row {
                        GarageRow::Truck => GarageRow::Cargo,
                        GarageRow::Route => GarageRow::Truck,
                        GarageRow::Cargo => GarageRow::Route,
                    };
                }
                (XK_DOWN, _) | (_, Some('s')) => {
                    self.garage_row = match self.garage_row {
                        GarageRow::Truck => GarageRow::Route,
                        GarageRow::Route => GarageRow::Cargo,
                        GarageRow::Cargo => GarageRow::Truck,
                    };
                }
                (XK_LEFT, _) | (_, Some('a')) => match self.garage_row {
                    GarageRow::Truck => {
                        self.selected_truck = (self.selected_truck + TRUCKS.len() - 1) % TRUCKS.len();
                    }
                    GarageRow::Route => {
                        self.selected_route = (self.selected_route + ROUTES.len() - 1) % ROUTES.len();
                    }
                    GarageRow::Cargo => {
                        self.selected_cargo = (self.selected_cargo + CARGOS.len() - 1) % CARGOS.len();
                    }
                },
                (XK_RIGHT, _) | (_, Some('d')) => match self.garage_row {
                    GarageRow::Truck => {
                        self.selected_truck = (self.selected_truck + 1) % TRUCKS.len();
                    }
                    GarageRow::Route => {
                        self.selected_route = (self.selected_route + 1) % ROUTES.len();
                    }
                    GarageRow::Cargo => {
                        self.selected_cargo = (self.selected_cargo + 1) % CARGOS.len();
                    }
                },
                (XK_RETURN, _) => self.start_or_buy(),
                _ => {}
            },
            GamePhase::Driving => {
                let truck = &TRUCKS[self.selected_truck];
                let cargo = &CARGOS[self.selected_cargo];
                let heavy_penalty = if cargo.heavy {
                    (12 - truck.torque * 2).max(2)
                } else {
                    0
                };
                let effective_max = (truck.max_speed - heavy_penalty).max(65);
                match (keysym, low) {
                    (XK_LEFT, _) | (_, Some('a')) => self.lane = (self.lane - 1).clamp(0, 2),
                    (XK_RIGHT, _) | (_, Some('d')) => self.lane = (self.lane + 1).clamp(0, 2),
                    (XK_UP, _) | (_, Some('w')) => {
                        self.speed = (self.speed + 10).min(effective_max);
                    }
                    (XK_DOWN, _) | (_, Some('s')) => {
                        self.speed = (self.speed - 10).max(20);
                    }
                    _ => {}
                }
            }
            GamePhase::Summary => {
                if keysym == XK_RETURN || low == Some('r') {
                    self.phase = GamePhase::Garage;
                }
            }
        }
    }

    pub fn tick(&mut self) {
        if self.phase != GamePhase::Driving {
            return;
        }
        let truck = &TRUCKS[self.selected_truck];
        let route = &ROUTES[self.selected_route];
        let cargo = &CARGOS[self.selected_cargo];

        let km_step = self.speed as f32 / 110.0;
        self.dist_done += km_step;

        let heavy_fuel = if cargo.heavy { 1.15 } else { 1.0 };
        self.fuel -= truck.fuel_rate * heavy_fuel * (self.speed as f32 / 75.0);
        self.ticks_left -= 1;
        self.road_offset = (self.road_offset + (self.speed / 14).max(2)) % 20;

        for ent in &mut self.entities {
            ent.y += 1;
        }

        let mut msg: Option<String> = None;
        for ent in &self.entities {
            if ent.y == 13 && ent.lane == self.lane {
                match ent.kind {
                    RoadEntityKind::Car => {
                        let dmg = (24 - truck.armor * 2).max(8);
                        self.hp -= dmg;
                        if cargo.fragile {
                            self.cargo_hp = (self.cargo_hp - 30).max(0);
                        }
                        self.speed = 30;
                        msg = Some(format!("STLUCZKA! -{}% STANU AUTA", dmg));
                    }
                    RoadEntityKind::Bump => {
                        if self.speed > 65 {
                            let dmg = (14 - truck.armor * 2).max(2);
                            self.hp -= dmg;
                            if cargo.fragile {
                                self.cargo_hp = (self.cargo_hp - 12).max(0);
                            }
                            msg = Some("WYBOJE! ZWOLNIJ PONIZEJ 65 KM/H".to_string());
                        }
                    }
                    RoadEntityKind::GasStation => {
                        if self.cash >= 40 && self.fuel < 95.0 {
                            self.cash -= 40;
                            self.fuel = (self.fuel + 50.0).min(100.0);
                            msg = Some("CPN: ZATANKOWANO +50% (-$40)".to_string());
                        }
                    }
                    RoadEntityKind::ServicePoint => {
                        if self.cash >= 60 && self.hp < 95 {
                            self.cash -= 60;
                            self.hp = (self.hp + 40).min(100);
                            msg = Some("WARSZTAT: NAPRAWA +40% (-$60)".to_string());
                        }
                    }
                    RoadEntityKind::Radar => {
                        if self.speed > route.speed_limit {
                            self.fines += 120;
                            msg = Some(format!(
                                "RADAR! LIMIT {} KM/H -> MANDAT $120",
                                route.speed_limit
                            ));
                        }
                    }
                }
            }
        }
        if let Some(m) = msg {
            self.last_msg = m;
        }

        self.entities.retain(|e| e.y <= 14);

        if self.next_rand() % 10 < 4 && !self.entities.iter().any(|e| e.y < 3) {
            let roll = self.next_rand() % 24;
            let (lane, kind) = if roll < route.gas_chance {
                (2, RoadEntityKind::GasStation)
            } else if roll == route.gas_chance {
                (2, RoadEntityKind::ServicePoint)
            } else if roll < route.gas_chance + 3 {
                (2, RoadEntityKind::Radar)
            } else if roll < route.gas_chance + 3 + route.bump_chance {
                ((self.next_rand() % 3) as i32, RoadEntityKind::Bump)
            } else {
                ((self.next_rand() % 3) as i32, RoadEntityKind::Car)
            };
            self.entities.push(RoadEntity { lane, y: 0, kind });
        }

        if self.fuel <= 0.0 {
            self.cash = (self.cash - 100).max(0);
            self.summary_lines = vec![
                "PRZYCZYNA: BRAK PALIWA NA TRASIE".to_string(),
                "KOSZT HOLOWANIA DO BAZY: -$100".to_string(),
            ];
            self.phase = GamePhase::Summary;
        } else if self.hp <= 0 {
            self.cash = (self.cash - 150).max(0);
            self.summary_lines = vec![
                "PRZYCZYNA: CALKOWITA AWARIA CIAGNIKU".to_string(),
                "KOSZT REMONTU SILNIKA: -$150".to_string(),
            ];
            self.phase = GamePhase::Summary;
        } else if self.ticks_left <= 0 {
            self.summary_lines = vec![
                "PRZYCZYNA: PRZEKROCZONO LIMIT CZASU".to_string(),
                "KLIENT ODMOWIL WYPLATY FRACHTU ($0)".to_string(),
            ];
            self.phase = GamePhase::Summary;
        } else if self.dist_done >= route.distance_km {
            let gross = route.base_reward + cargo.reward_bonus;
            let cargo_cut = if cargo.fragile {
                ((100 - self.cargo_hp) * 2).max(0)
            } else {
                0
            };
            let net = (gross - self.fines - cargo_cut).max(50);
            self.cash += net;
            self.deliveries += 1;
            self.summary_lines = vec![
                format!("FRACHT BAZOWY + LADUNEK : +${}", gross),
                format!("MANDATY MILICYJNE       : -${}", self.fines),
                format!("STRATY W LADUNKU ({}%) : -${}", 100 - self.cargo_hp, cargo_cut),
                format!("ZYSK NETTO Z KURSU      : +${}", net),
            ];
            self.phase = GamePhase::Summary;
        }
    }

    /// Widok z góry całego zestawu:
    /// - mniejszy kwadrat kabiny z 2 kołami po bokach,
    /// - 3x dłuższa przyczepa za kabiną,
    /// - na ostatniej osi przyczepy koła bliźniacze (po 2 kółka na stronę).
    pub fn draw_top_down_rig(
        c: &mut Canvas,
        lane_x: i32,
        lane_w: i32,
        head_y: i32,
        fg: u32,
        shade: u32,
    ) {
        let wheel_w = 2;
        let wheel_h = 4;
        let cab_w = 8;
        let cab_h = 8; // mniejszy kwadrat kabiny
        let trailer_w = 10;
        let trailer_h = cab_h * 3; // 3x dłuższa przyczepa

        let cab_x = lane_x + (lane_w - cab_w) / 2;
        let cab_y = head_y;

        // 2 koła na kabinie (lewe i prawe)
        c.fill_rect(
            Rect {
                x: cab_x - wheel_w,
                y: cab_y + 2,
                w: wheel_w,
                h: wheel_h,
            },
            fg,
        );
        c.fill_rect(
            Rect {
                x: cab_x + cab_w,
                y: cab_y + 2,
                w: wheel_w,
                h: wheel_h,
            },
            fg,
        );

        // Mniejszy kwadrat kabiny
        c.fill_rect(
            Rect {
                x: cab_x,
                y: cab_y,
                w: cab_w,
                h: cab_h,
            },
            fg,
        );
        c.stroke_rect(
            Rect {
                x: cab_x + 1,
                y: cab_y + 1,
                w: cab_w - 2,
                h: cab_h - 3,
            },
            1,
            shade,
        );

        // Przyczepa 3x dłuższa za kabiną
        let trailer_x = lane_x + (lane_w - trailer_w) / 2;
        let trailer_y = cab_y + cab_h + 1;
        c.fill_rect(
            Rect {
                x: trailer_x,
                y: trailer_y,
                w: trailer_w,
                h: trailer_h,
            },
            shade,
        );
        c.stroke_rect(
            Rect {
                x: trailer_x,
                y: trailer_y,
                w: trailer_w,
                h: trailer_h,
            },
            1,
            fg,
        );

        // Ostatnia oś przyczepy: koła bliźniacze po obu stronach
        let rear_axle_y = trailer_y + trailer_h - wheel_h - 1;
        for twin in 0..2 {
            let ty = rear_axle_y - twin * (wheel_h + 1);
            // lewe bliźniaki
            c.fill_rect(
                Rect {
                    x: trailer_x - wheel_w,
                    y: ty,
                    w: wheel_w,
                    h: wheel_h,
                },
                fg,
            );
            // prawe bliźniaki
            c.fill_rect(
                Rect {
                    x: trailer_x + trailer_w,
                    y: ty,
                    w: wheel_w,
                    h: wheel_h,
                },
                fg,
            );
        }
    }

    fn draw_truck_preview(&self, c: &mut Canvas, box_r: Rect, fg: u32, shade: u32) {
        c.stroke_rect(box_r, 1, fg);
        if let Some(bmp) = &self.truck_bmps[self.selected_truck] {
            if draw_bmp_monochrome(
                c,
                box_r.x + 2,
                box_r.y + 2,
                box_r.w - 4,
                box_r.h - 4,
                bmp,
                fg,
                shade,
            ) {
                return;
            }
        }
        // Podgląd zestawu z góry w okienku garażu (obrócony poziomo tak, by zmieścił się w ramce)
        let x = box_r.x + 8;
        let y = box_r.y + 12;
        let cab_w = 10;
        let cab_h = 10;
        let trailer_w = cab_w * 3;
        let trailer_h = 12;
        // Przyczepa 3x dłuższa z tyłu (po lewej)
        c.fill_rect(Rect { x, y, w: trailer_w, h: trailer_h }, shade);
        c.stroke_rect(Rect { x, y, w: trailer_w, h: trailer_h }, 1, fg);
        // Koła bliźniacze na ostatniej osi przyczepy (góra i dół)
        for twin in 0..2 {
            let wx = x + 3 + twin * 5;
            c.fill_rect(Rect { x: wx, y: y - 2, w: 3, h: 2 }, fg);
            c.fill_rect(Rect { x: wx, y: y + trailer_h, w: 3, h: 2 }, fg);
        }
        // Mniejszy kwadrat kabiny (po prawej) + 2 koła po bokach
        let cab_x = x + trailer_w + 2;
        let cab_y = y + 1;
        c.fill_rect(Rect { x: cab_x, y: cab_y, w: cab_w, h: cab_h }, fg);
        c.fill_rect(Rect { x: cab_x + 3, y: cab_y - 2, w: 4, h: 2 }, fg);
        c.fill_rect(Rect { x: cab_x + 3, y: cab_y + cab_h, w: 4, h: 2 }, fg);
    }

    pub fn draw(&self, c: &mut Canvas, area: Rect, fg: u32, shade: u32) {
        let x0 = area.x + 8;
        let y0 = area.y + 4;

        match self.phase {
            GamePhase::Garage => {
                let truck = &TRUCKS[self.selected_truck];
                let cargo = &CARGOS[self.selected_cargo];
                let owned = self.unlocked[self.selected_truck];

                c.draw_text(
                    x0,
                    y0,
                    &format!(
                        "HARD TRUCK [M/TAB=WYSCIGI] | KASA: ${} | KURSY: {}",
                        self.cash, self.deliveries
                    ),
                    1,
                    fg,
                );

                let truck_box = Rect {
                    x: x0,
                    y: y0 + 12,
                    w: area.w - 16,
                    h: 56,
                };
                if self.garage_row == GarageRow::Truck {
                    c.stroke_rect(truck_box, 2, fg);
                } else {
                    c.stroke_rect(truck_box, 1, shade);
                }
                self.draw_truck_preview(
                    c,
                    Rect {
                        x: x0 + 6,
                        y: y0 + 17,
                        w: 102,
                        h: 46,
                    },
                    fg,
                    shade,
                );
                let tx = x0 + 116;
                c.draw_text(
                    tx,
                    y0 + 17,
                    &format!("< {} ({}, {}) >", truck.name, truck.year, truck.country),
                    1,
                    fg,
                );
                c.draw_text(
                    tx,
                    y0 + 30,
                    &format!(
                        "VMAX:{} | PANCERZ:{}/5 | MOC:{}/5",
                        truck.max_speed, truck.armor, truck.torque
                    ),
                    1,
                    fg,
                );
                let status = if owned {
                    "W GARAZU [GOTOWY DO DROGI]".to_string()
                } else {
                    format!("ZABLOKOWANY | CENA: ${} [ENTER = KUP]", truck.price)
                };
                c.draw_text(tx, y0 + 43, &status, 1, fg);

                let route_hdr_y = y0 + 74;
                c.draw_text(
                    x0,
                    route_hdr_y,
                    if self.garage_row == GarageRow::Route {
                        "> TRASA [LEWO/PRAWO]:"
                    } else {
                        "  TRASA:"
                    },
                    1,
                    fg,
                );
                for (i, r) in ROUTES.iter().enumerate() {
                    let ry = route_hdr_y + 12 + i as i32 * 22;
                    let row_r = Rect {
                        x: x0,
                        y: ry,
                        w: area.w - 16,
                        h: 20,
                    };
                    if i == self.selected_route {
                        c.fill_rect(row_r, shade);
                        if self.garage_row == GarageRow::Route {
                            c.stroke_rect(row_r, 1, fg);
                        }
                    }
                    c.draw_text(
                        x0 + 5,
                        ry + 3,
                        &format!(
                            "{} | {}km | ${} | LIM {}",
                            r.name, r.distance_km as i32, r.base_reward, r.speed_limit
                        ),
                        1,
                        fg,
                    );
                    c.draw_text(x0 + 5, ry + 12, r.desc, 1, fg);
                }

                let cargo_y = route_hdr_y + 82;
                let cargo_box = Rect {
                    x: x0,
                    y: cargo_y,
                    w: area.w - 16,
                    h: 18,
                };
                if self.garage_row == GarageRow::Cargo {
                    c.fill_rect(cargo_box, shade);
                    c.stroke_rect(cargo_box, 1, fg);
                }
                let tag = if cargo.fragile {
                    "DELIKATNY"
                } else if cargo.heavy {
                    "CIEZKI"
                } else {
                    "STANDARD"
                };
                c.draw_text(
                    x0 + 5,
                    cargo_y + 5,
                    &format!("LADUNEK: < {} [{}] +${} >", cargo.name, tag, cargo.reward_bonus),
                    1,
                    fg,
                );

                c.draw_text(x0, area.y + area.h - 12, &self.last_msg, 1, fg);
            }
            GamePhase::Driving => {
                let route = &ROUTES[self.selected_route];
                let lane_w = 34;
                let cell_h = 12;
                let rx = x0 + 6;
                let ry = y0 + 12;
                let rw = lane_w * 3;
                let rh = cell_h * 15;

                c.stroke_rect(Rect { x: rx - 2, y: ry - 2, w: rw + 4, h: rh + 4 }, 2, fg);
                for l in 1..3 {
                    let lx = rx + l * lane_w;
                    let mut dy = -self.road_offset;
                    while dy < rh {
                        c.fill_rect(Rect { x: lx, y: ry + dy, w: 2, h: 8 }, shade);
                        dy += 20;
                    }
                }

                for ent in &self.entities {
                    let ex = rx + ent.lane * lane_w + 5;
                    let ey = ry + ent.y * cell_h;
                    match ent.kind {
                        RoadEntityKind::Car => {
                            c.fill_rect(Rect { x: ex + 2, y: ey, w: 20, h: 10 }, shade);
                            c.stroke_rect(Rect { x: ex + 2, y: ey, w: 20, h: 10 }, 1, fg);
                        }
                        RoadEntityKind::Bump => {
                            c.draw_text(ex + 2, ey + 2, "~~~", 1, fg);
                        }
                        RoadEntityKind::GasStation => {
                            c.fill_rect(Rect { x: ex - 1, y: ey, w: 26, h: 11 }, fg);
                            c.draw_text(ex + 1, ey + 2, "CPN", 1, shade);
                        }
                        RoadEntityKind::ServicePoint => {
                            c.fill_rect(Rect { x: ex - 1, y: ey, w: 26, h: 11 }, fg);
                            c.draw_text(ex + 1, ey + 2, "FIX", 1, shade);
                        }
                        RoadEntityKind::Radar => {
                            c.stroke_rect(Rect { x: ex, y: ey, w: 24, h: 10 }, 1, fg);
                            c.draw_text(ex + 2, ey + 2, "RAD", 1, fg);
                        }
                    }
                }

                // Widok zestawu z góry (kabina z 2 kołami + 3x dłuższa przyczepa z bliźniakami na ostatniej osi)
                let rig_head_y = ry + 11 * cell_h - 4;
                Self::draw_top_down_rig(c, rx + self.lane * lane_w, lane_w, rig_head_y, fg, shade);

                let ix = rx + rw + 16;
                c.draw_text(ix, ry, TRUCKS[self.selected_truck].name, 2, fg);
                c.draw_text(
                    ix,
                    ry + 22,
                    &format!("TRASA   : {:.0} / {:.0} KM", self.dist_done, route.distance_km),
                    1,
                    fg,
                );
                c.draw_text(
                    ix,
                    ry + 36,
                    &format!("PREDKOSC: {} KM/H (LIM {})", self.speed, route.speed_limit),
                    1,
                    fg,
                );
                c.draw_text(ix, ry + 50, &format!("PALIWO  : {:.0}%", self.fuel.max(0.0)), 1, fg);
                c.draw_text(
                    ix,
                    ry + 64,
                    &format!("CIAGNIK : {}% | LADUNEK: {}%", self.hp.max(0), self.cargo_hp),
                    1,
                    fg,
                );
                c.draw_text(
                    ix,
                    ry + 78,
                    &format!(
                        "CZAS    : {}s | MANDATY: ${}",
                        (self.ticks_left / 8).max(0),
                        self.fines
                    ),
                    1,
                    fg,
                );
                c.stroke_rect(
                    Rect {
                        x: ix,
                        y: ry + 96,
                        w: area.w - (ix - area.x) - 10,
                        h: 24,
                    },
                    1,
                    fg,
                );
                c.draw_text(ix + 4, ry + 104, &self.last_msg, 1, fg);
                c.draw_text(ix, ry + 130, "A/D: PAS | W/S: GAZ | M: WYSCIGI", 1, shade);
            }
            GamePhase::Summary => {
                c.draw_text(x0 + 16, y0 + 24, "PODSUMOWANIE KURSU", 2, fg);
                for (idx, line) in self.summary_lines.iter().enumerate() {
                    c.draw_text(x0 + 16, y0 + 58 + idx as i32 * 16, line, 1, fg);
                }
                c.draw_text(
                    x0 + 16,
                    y0 + 132,
                    &format!("STAN KONTA FIRMY: ${}", self.cash),
                    1,
                    fg,
                );
                c.draw_text(
                    x0 + 16,
                    y0 + 156,
                    "NACISNIJ [ENTER], ABY WROCIC DO GARAZU",
                    1,
                    fg,
                );
            }
        }
    }
}

fn load_bmp_24(path: &Path) -> Option<Vec<u8>> {
    let bytes = fs::read(path).ok()?;
    if bytes.len() >= 54 && &bytes[0..2] == b"BM" && u16::from_le_bytes([bytes[28], bytes[29]]) == 24
    {
        Some(bytes)
    } else {
        None
    }
}

fn draw_bmp_monochrome(
    c: &mut Canvas,
    x: i32,
    y: i32,
    max_w: i32,
    max_h: i32,
    bmp: &[u8],
    fg: u32,
    shade: u32,
) -> bool {
    if bmp.len() < 54 {
        return false;
    }
    let offset = u32::from_le_bytes([bmp[10], bmp[11], bmp[12], bmp[13]]) as usize;
    let w = i32::from_le_bytes([bmp[18], bmp[19], bmp[20], bmp[21]]);
    let h = i32::from_le_bytes([bmp[22], bmp[23], bmp[24], bmp[25]]);
    if w <= 0 || h == 0 {
        return false;
    }
    let abs_h = h.abs();
    let top_down = h < 0;
    let stride = ((w as usize * 3 + 3) / 4) * 4;
    let scale = (max_w as f64 / w as f64)
        .min(max_h as f64 / abs_h as f64)
        .min(1.0);
    let dw = ((w as f64 * scale).round() as i32).max(1);
    let dh = ((abs_h as f64 * scale).round() as i32).max(1);

    for py in 0..dh {
        for px in 0..dw {
            let sx = px * w / dw;
            let sy = py * abs_h / dh;
            let row = if top_down { sy } else { abs_h - 1 - sy };
            let idx = offset + row as usize * stride + sx as usize * 3;
            if idx + 2 < bmp.len() {
                let luma = (bmp[idx + 2] as u32 * 30
                    + bmp[idx + 1] as u32 * 59
                    + bmp[idx] as u32 * 11)
                    / 100;
                if luma < 90 {
                    c.set_pixel(x + px, y + py, fg);
                } else if luma < 170 {
                    c.set_pixel(x + px, y + py, shade);
                }
            }
        }
    }
    true
}
