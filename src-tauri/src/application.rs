//! 路由应用流程：根据真实网络判断状态，记录变更并控制启用、撤销和失败回滚。
//!
//! # 作者
//! lhy

use crate::domain::{plan, Adapter, AppResult, Config, Route};
use serde::Serialize;

/// 网络操作边界，隔离 Windows 实现与测试替身。
///
/// # 作者
/// lhy
pub trait Network {
    /// 读取当前可用的 IPv4 网卡信息。
    ///
    /// # 作者
    /// lhy
    fn adapters(&self) -> AppResult<Vec<Adapter>>;
    /// 读取系统当前 IPv4 路由表。
    ///
    /// # 作者
    /// lhy
    fn routes(&self) -> AppResult<Vec<Route>>;
    /// 新增指定的临时 IPv4 路由。
    ///
    /// # 作者
    /// lhy
    fn add(&mut self, route: &Route) -> AppResult<()>;
    /// 移除指定的临时 IPv4 路由。
    ///
    /// # 作者
    /// lhy
    fn remove(&mut self, route: &Route) -> AppResult<()>;
}
/// 单条路由变更及其新增或移除方向。
///
/// # 作者
/// lhy
#[derive(Clone, Debug)]
pub struct Change {
    /// 本条变更涉及的路由。
    pub route: Route,
    /// 是否由本次操作新增；否则为本次移除。
    pub added: bool,
}
/// 当前进程的分流配置、网卡环境与待撤销变更。
///
/// # 作者
/// lhy
#[derive(Clone, Debug)]
pub struct Recovery {
    /// 保存的有效分流配置。
    pub config: Config,
    /// 启用时保存的两张接口及其 IPv4 环境。
    pub adapters: Vec<Adapter>,
    /// 尚待撤销的路由变更列表。
    pub changes: Vec<Change>,
}
/// 撤销记录存储边界。
///
/// # 作者
/// lhy
pub trait Journal {
    /// 读取存储中的撤销记录。
    ///
    /// # 作者
    /// lhy
    fn load(&self) -> AppResult<Option<Recovery>>;
    /// 保存或清空撤销记录。
    ///
    /// # 作者
    /// lhy
    fn save(&mut self, record: Option<&Recovery>) -> AppResult<()>;
}
/// 根据实际网卡和路由判定的分流状态。
///
/// # 作者
/// lhy
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum RoutingStatus {
    /// 当前配置未生效。
    Inactive,
    /// 实际路由与配置匹配。
    Active,
    /// 本次记录对应的网络环境或路由发生变化。
    Changed,
}
/// 组合网络与记录存储的分流应用服务。
///
/// # 作者
/// lhy
pub struct Service<N, J> {
    /// 执行路由读写的网络实现。
    pub network: N,
    /// 撤销记录存储实现。
    pub journal: J,
}
/// 比较本次记录与当前网卡环境，允许本工具移除默认路由导致的网关缺失。
///
/// # 作者
/// lhy
fn same_environment(record: &Recovery, current: &[Adapter]) -> bool {
    record.adapters.iter().all(|old| {
        current.iter().any(|a| {
            let mut before = old.addresses.clone();
            before.sort();
            let mut after = a.addresses.clone();
            after.sort();
            a.id == old.id
                && before == after
                && (a.gateway == old.gateway
                    || (a.gateway.is_empty()
                        && record.changes.iter().any(|c| {
                            !c.added
                                && c.route.prefix == 0
                                && c.route.interface == old.id
                                && c.route.gateway.to_string() == old.gateway
                        })))
        })
    })
}

/// 只管理用户所选两张网卡的默认路由，其他接口（如 VPN 的 TUN）由各自的软件管理。
fn managed_defaults<'a>(
    config: &'a Config,
    routes: &'a [Route],
) -> impl Iterator<Item = &'a Route> {
    routes.iter().filter(move |r| {
        r.prefix == 0 && (r.interface == config.internal_id || r.interface == config.external_id)
    })
}

/// 内网目标网段在所有接口上都要检查，已有的更具体路由仍由系统匹配。
fn has_internal_conflict(routes: &[Route], internal: &Route) -> bool {
    routes.iter().any(|r| {
        r.network == internal.network && r.prefix == internal.prefix && !r.same_key(internal)
    })
}

fn required_routes_match(routes: &[Route], desired: &[Route]) -> bool {
    desired.iter().all(|d| routes.iter().any(|r| r.same_key(d)))
        && !has_internal_conflict(routes, &desired[0])
}

impl<N: Network, J: Journal> Service<N, J> {
    /// 只返回当前进程中仍有待撤销变更的记录。
    ///
    /// # 作者
    /// lhy
    pub fn current_record(&self) -> AppResult<Option<Recovery>> {
        Ok(self.journal.load()?.filter(|r| !r.changes.is_empty()))
    }
    /// 判断当前进程是否存在尚未撤销的记录。
    ///
    /// # 作者
    /// lhy
    pub fn pending(&self) -> AppResult<bool> {
        Ok(self.current_record()?.is_some())
    }
    /// 结合实际路由、接口和本次记录判定分流状态。
    ///
    /// # 作者
    /// lhy
    pub fn status(
        &self,
        config: Option<&Config>,
        adapters: &[Adapter],
        routes: &[Route],
    ) -> AppResult<RoutingStatus> {
        let record = self.current_record()?;
        let Some(c) = record.as_ref().map(|r| &r.config).or(config) else {
            return Ok(RoutingStatus::Inactive);
        };
        if let Some(r) = &record {
            if !same_environment(r, adapters) {
                return Ok(RoutingStatus::Changed);
            }
        }
        let Ok(desired) = plan(c, adapters) else {
            return Ok(if record.is_some() {
                RoutingStatus::Changed
            } else {
                RoutingStatus::Inactive
            });
        };
        let active = record.as_ref().is_none_or(|r| {
            r.changes
                .iter()
                .all(|change| routes.contains(&change.route) == change.added)
        }) && required_routes_match(routes, &desired)
            && managed_defaults(c, routes).all(|r| r.same_key(&desired[1]));
        Ok(if active {
            RoutingStatus::Active
        } else if record.is_some() {
            RoutingStatus::Changed
        } else {
            RoutingStatus::Inactive
        })
    }
    /// 保存变更意图后写入路由，校验实际状态；失败时尝试回滚。
    ///
    /// 先写记录再修改系统，避免部分成功后丢失撤销依据。
    ///
    /// # 参数
    /// - `config`：本次需要应用的分流配置。
    ///
    /// # 错误
    /// 已有待撤销记录、内网目标网段的出口冲突或写入校验失败时返回错误。
    ///
    /// # 作者
    /// lhy
    pub fn enable(&mut self, config: &Config) -> AppResult<()> {
        if self.pending()? {
            return Err("请先停止分流再启用".into());
        }
        let adapters = self.network.adapters()?;
        let mut desired = plan(config, &adapters)?;
        let current = self.network.routes()?;
        if let Some(old) = current.iter().find(|r| r.same_key(&desired[1])) {
            desired[1] = old.clone();
        }
        if has_internal_conflict(&current, &desired[0]) {
            return Err("目标内网路由出口不匹配，请检查当前路由".into());
        }
        if let Some(old) = current.iter().find(|r| r.same_key(&desired[0])) {
            desired[0] = old.clone();
        }
        let mut changes = Vec::new();
        for route in &desired {
            if !current.contains(route) {
                changes.push(Change {
                    route: route.clone(),
                    added: true,
                });
            }
        }
        for route in managed_defaults(config, &current) {
            if route != &desired[1] {
                changes.push(Change {
                    route: route.clone(),
                    added: false,
                });
            }
        }
        let record = Recovery {
            config: config.clone(),
            adapters: adapters
                .into_iter()
                .filter(|a| a.id == config.internal_id || a.id == config.external_id)
                .collect(),
            changes,
        };
        // 先记录操作意图，即使后续只完成部分写入，也能据此回滚。
        self.journal.save(Some(&record))?;
        let result: AppResult<()> = (|| {
            for change in &record.changes {
                if change.added {
                    self.network.add(&change.route)?;
                } else {
                    self.network.remove(&change.route)?;
                }
            }
            if self.status(
                Some(config),
                &self.network.adapters()?,
                &self.network.routes()?,
            )? != RoutingStatus::Active
            {
                return Err("写入后的实际路由校验失败".into());
            }
            Ok(())
        })();
        if let Err(error) = result {
            return match self.undo(true) {
                Ok(()) => Err(format!("启用失败，已撤销：{error}")),
                Err(undo) => Err(format!(
                    "启用失败：{error}；撤销未完成：{undo}。记录已保留。"
                )),
            };
        }
        Ok(())
    }
    /// 只重新移除同一网络中恢复的、已记录的默认路由。
    pub fn reapply(&mut self) -> AppResult<()> {
        let record = self.current_record()?.ok_or("当前没有可重新应用的分流")?;
        let adapters = self.network.adapters()?;
        if !same_environment(&record, &adapters) {
            return Err("网卡、IP 或网关已变化，请恢复原网络后重试".into());
        }
        let routes = self.network.routes()?;
        let desired = plan(&record.config, &adapters)?;
        if !required_routes_match(&routes, &desired)
            || record.changes.iter().any(|c| {
                (c.added && !routes.contains(&c.route))
                    || routes.iter().any(|r| r.same_key(&c.route) && r != &c.route)
            })
            || managed_defaults(&record.config, &routes).any(|r| {
                !r.same_key(&desired[1])
                    && !record.changes.iter().any(|c| !c.added && c.route == *r)
            })
        {
            return Err("相关路由已变化，无法重新应用，请检查当前路由".into());
        }
        for change in record.changes.iter().filter(|c| !c.added) {
            if routes.contains(&change.route) {
                self.network.remove(&change.route)?;
            }
        }
        if self.status(
            Some(&record.config),
            &self.network.adapters()?,
            &self.network.routes()?,
        )? != RoutingStatus::Active
        {
            return Err("重新应用后的路由校验失败，请检查当前路由".into());
        }
        Ok(())
    }

    /// 按本次记录撤销修改，先检查网卡环境及相关路由是否仍匹配。
    ///
    /// # 作者
    /// lhy
    pub fn restore(&mut self) -> AppResult<()> {
        self.undo(false)
    }
    /// 逆序撤销已记录变更，每步校验并保存进度；失败回滚允许尚未执行的意图。
    ///
    /// 逐步保存剩余记录，允许失败后继续处理未完成部分。
    ///
    /// # 参数
    /// - `rollback`：是否为启用失败后的回滚，允许记录中的部分写入尚未执行。
    ///
    /// # 错误
    /// 环境不匹配、相关路由被外部修改或逐步校验失败时停止并保留剩余记录。
    ///
    /// # 作者
    /// lhy
    fn undo(&mut self, rollback: bool) -> AppResult<()> {
        let Some(mut record) = self.current_record()? else {
            return Ok(());
        };
        if !same_environment(&record, &self.network.adapters()?) {
            return Err("网卡、IP 或网关已变化，已停止撤销；请检查当前网络".into());
        }
        let current = self.network.routes()?;
        for change in &record.changes {
            if !rollback && current.contains(&change.route) != change.added {
                return Err("相关路由已变化，已停止撤销；请检查当前路由".into());
            }
            if let Some(found) = current.iter().find(|r| r.same_key(&change.route)) {
                if found != &change.route {
                    return Err("相关路由已被其他软件修改，已停止撤销".into());
                }
            }
        }
        // 逆序处理，并在每步成功后缩短记录，避免失败重试时重复撤销。
        while let Some(change) = record.changes.last() {
            let current = self.network.routes()?;
            let found = current.iter().find(|r| r.same_key(&change.route));
            if let Some(found) = found {
                if found != &change.route {
                    return Err("路由在撤销期间发生变化，已停止操作".into());
                }
            }
            if change.added {
                if found.is_some() {
                    self.network.remove(&change.route)?;
                }
            } else if found.is_none() {
                self.network.add(&change.route)?;
            }
            let after = self.network.routes()?;
            let exists = after.contains(&change.route);
            if exists == change.added {
                return Err("撤销后的路由校验失败，记录已保留".into());
            }
            record.changes.pop();
            self.journal.save(Some(&record))?;
        }
        self.journal.save(None)
    }
}

/// 当前进程的内存撤销记录存储。
///
/// # 作者
/// lhy
#[derive(Default)]
pub struct Memory(Option<Recovery>);
impl Journal for Memory {
    /// 读取内存中的撤销记录。
    ///
    /// # 作者
    /// lhy
    fn load(&self) -> AppResult<Option<Recovery>> {
        Ok(self.0.clone())
    }
    /// 替换内存中的撤销记录。
    ///
    /// # 作者
    /// lhy
    fn save(&mut self, r: Option<&Recovery>) -> AppResult<()> {
        self.0 = r.cloned();
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::tests::fixture;
    /// 支持模拟写入失败和路由变化的网络测试替身。
    ///
    /// # 作者
    /// lhy
    struct Fake {
        /// 启用时保存的两张接口及其 IPv4 环境。
        adapters: Vec<Adapter>,
        /// 测试网络中的路由条目列表。
        rows: Vec<Route>,
        /// 是否模拟下一次写入失败。
        fail_once: bool,
    }
    impl Network for Fake {
        /// 返回测试网络中的接口快照。
        ///
        /// # 作者
        /// lhy
        fn adapters(&self) -> AppResult<Vec<Adapter>> {
            Ok(self.adapters.clone())
        }
        /// 返回测试网络中的路由快照。
        ///
        /// # 作者
        /// lhy
        fn routes(&self) -> AppResult<Vec<Route>> {
            Ok(self.rows.clone())
        }
        /// 向测试路由表新增路由，并支持模拟一次失败。
        ///
        /// # 作者
        /// lhy
        fn add(&mut self, r: &Route) -> AppResult<()> {
            if self.fail_once {
                self.fail_once = false;
                return Err("injected".into());
            }
            self.rows.push(r.clone());
            Ok(())
        }
        /// 从测试路由表中移除匹配路由。
        ///
        /// # 作者
        /// lhy
        fn remove(&mut self, r: &Route) -> AppResult<()> {
            self.rows.retain(|v| v != r);
            Ok(())
        }
    }
    /// 构造应用流程测试所需的网络替身、存储和原始路由。
    ///
    /// # 作者
    /// lhy
    fn setup() -> (Config, Service<Fake, Memory>, Vec<Route>) {
        let (c, a) = fixture();
        let mut old = plan(&c, &a).unwrap();
        old.remove(0);
        old[0].metric = 35;
        old[0].protocol = 16;
        let mut internal = old[0].clone();
        internal.interface = c.internal_id.clone();
        internal.gateway = c.internal_gateway.parse().unwrap();
        old.push(internal);
        (
            c,
            Service {
                network: Fake {
                    adapters: a,
                    rows: old.clone(),
                    fail_once: false,
                },
                journal: Memory::default(),
            },
            old,
        )
    }
    /// 验证重复启用与撤销后可回到原始路由状态。
    ///
    /// # 作者
    /// lhy
    #[test]
    fn enable_restore_repeat() {
        let (c, mut s, old) = setup();
        s.enable(&c).unwrap();
        assert!(s.pending().unwrap());
        assert_eq!(
            s.status(Some(&c), &s.network.adapters, &s.network.rows)
                .unwrap(),
            RoutingStatus::Active
        );
        assert!(s.enable(&c).is_err());
        s.restore().unwrap();
        let mut actual = s.network.rows;
        actual.sort_by_key(|r| r.interface.clone());
        let mut old = old;
        old.sort_by_key(|r| r.interface.clone());
        assert_eq!(actual, old);
    }
    #[test]
    fn reapply_removes_returned_default_and_keeps_recovery() {
        let (c, mut s, old) = setup();
        s.enable(&c).unwrap();
        let internal = old
            .iter()
            .find(|r| r.interface == c.internal_id)
            .unwrap()
            .clone();
        s.network.rows.push(internal);
        s.reapply().unwrap();
        assert_eq!(
            s.status(Some(&c), &s.network.adapters, &s.network.rows)
                .unwrap(),
            RoutingStatus::Active
        );
        s.reapply().unwrap();
        s.restore().unwrap();
        assert_eq!(s.network.rows.len(), old.len());
        assert!(old.iter().all(|r| s.network.rows.contains(r)));
    }

    #[test]
    fn reapply_rejects_changed_network_without_writing() {
        let (c, mut s, _) = setup();
        s.enable(&c).unwrap();
        s.network.adapters[0].addresses.clear();
        let before = s.network.rows.clone();
        assert!(s.reapply().is_err());
        assert_eq!(s.network.rows, before);
        assert!(s.pending().unwrap());
    }

    #[test]
    fn reuses_existing_internal_route_without_removing_it() {
        let (c, mut s, _) = setup();
        let mut existing = plan(&c, &s.network.adapters).unwrap().remove(0);
        existing.metric = 123;
        existing.protocol = 16;
        s.network.rows.push(existing.clone());
        let before = s.network.rows.clone();
        s.enable(&c).unwrap();
        assert_eq!(
            s.status(Some(&c), &s.network.adapters, &s.network.rows)
                .unwrap(),
            RoutingStatus::Active
        );
        assert_eq!(
            s.network
                .rows
                .iter()
                .filter(|r| r.same_key(&existing))
                .count(),
            1
        );
        s.restore().unwrap();
        assert_eq!(s.network.rows.len(), before.len());
        assert!(before.iter().all(|r| s.network.rows.contains(r)));
    }

    #[test]
    fn conflicting_internal_route_is_rejected_without_changes() {
        let (c, mut s, _) = setup();
        let mut conflicting = plan(&c, &s.network.adapters).unwrap().remove(0);
        conflicting.gateway = "10.9.127.253".parse().unwrap();
        s.network.rows.push(conflicting);
        let before = s.network.rows.clone();
        assert!(s.enable(&c).is_err());
        assert_eq!(s.network.rows, before);
        assert!(!s.pending().unwrap());
    }

    /// 验证相关路由缺失时停止手动撤销，但允许失败流程回滚。
    ///
    /// # 作者
    /// lhy
    #[test]
    fn missing_route_stops_manual_undo_but_not_failure_rollback() {
        let (c, mut s, _) = setup();
        s.enable(&c).unwrap();
        s.network.rows.retain(|r| r.prefix != 8);
        let before = s.network.rows.clone();
        assert!(s.restore().is_err());
        assert_eq!(s.network.rows, before);
    }
    /// 验证工具自行移除默认路由不会被误判为网卡环境变化。
    ///
    /// # 作者
    /// lhy
    #[test]
    fn own_default_removal_does_not_look_like_network_change() {
        let (c, mut s, _) = setup();
        s.enable(&c).unwrap();
        s.network.adapters[0].gateway.clear();
        assert_eq!(
            s.status(Some(&c), &s.network.adapters, &s.network.rows)
                .unwrap(),
            RoutingStatus::Active
        );
        s.restore().unwrap();
    }
    /// 验证路由写入失败后尝试回滚已执行变更。
    ///
    /// # 作者
    /// lhy
    #[test]
    fn failure_rolls_back() {
        let (c, mut s, old) = setup();
        s.network.fail_once = true;
        assert!(s.enable(&c).is_err());
        assert_eq!(s.network.rows, old);
        assert!(!s.pending().unwrap());
    }
    /// 验证重启后不执行旧记录，也不阻止重新启用。
    ///
    /// # 作者
    /// lhy
    #[test]
    fn new_process_does_not_replay_old_routes() {
        let (c, mut s, old) = setup();
        s.enable(&c).unwrap();
        s.journal = Memory::default();
        s.network.rows = old.clone();
        assert!(!s.pending().unwrap());
        s.restore().unwrap();
        assert_eq!(s.network.rows, old);
        assert_eq!(
            s.status(Some(&c), &s.network.adapters, &s.network.rows)
                .unwrap(),
            RoutingStatus::Inactive
        );
        s.enable(&c).unwrap();
    }
    /// 验证网卡环境变化后停止撤销。
    ///
    /// # 作者
    /// lhy
    #[test]
    fn network_change_stops_undo() {
        let (c, mut s, _) = setup();
        s.enable(&c).unwrap();
        s.network.adapters[0].addresses = vec!["10.9.127.3/24".into()];
        let before = s.network.rows.clone();
        assert!(s.restore().is_err());
        assert_eq!(s.network.rows, before);
        assert!(s.pending().unwrap());
    }
    /// 验证外部修改相关路由时，在开始撤销前停止操作。
    ///
    /// # 作者
    /// lhy
    #[test]
    fn external_route_change_stops_before_any_undo() {
        let (c, mut s, _) = setup();
        s.enable(&c).unwrap();
        s.network
            .rows
            .iter_mut()
            .find(|r| r.prefix == 8)
            .unwrap()
            .metric += 1;
        let before = s.network.rows.clone();
        assert!(s.restore().is_err());
        assert_eq!(s.network.rows, before);
        assert_eq!(
            s.status(Some(&c), &s.network.adapters, &s.network.rows)
                .unwrap(),
            RoutingStatus::Changed
        );
    }
    fn vpn_default() -> Route {
        Route {
            interface: "3".into(),
            network: "0.0.0.0".parse().unwrap(),
            prefix: 0,
            gateway: "198.18.0.2".parse().unwrap(),
            metric: 0,
            protocol: 3,
        }
    }

    fn current_status(s: &Service<Fake, Memory>) -> RoutingStatus {
        s.status(None, &s.network.adapters, &s.network.rows)
            .unwrap()
    }

    #[test]
    fn enable_and_restore_leave_an_existing_vpn_alone() {
        let (c, mut s, old) = setup();
        let vpn = vpn_default();
        s.network.rows.push(vpn.clone());
        s.enable(&c).unwrap();
        assert_eq!(current_status(&s), RoutingStatus::Active);
        assert!(s.network.rows.contains(&vpn));
        let record = s.current_record().unwrap().unwrap();
        assert!(record
            .changes
            .iter()
            .all(|v| v.route.interface != vpn.interface));

        // VPN 自行断开后，撤销分流也不能把它的默认路由加回来。
        s.network.rows.retain(|r| r != &vpn);
        assert_eq!(current_status(&s), RoutingStatus::Active);
        s.restore().unwrap();
        assert_eq!(s.network.rows, old);
        assert!(!s.pending().unwrap());
    }

    #[test]
    fn vpn_can_start_after_enable_and_survive_reapply_and_restore() {
        let (c, mut s, mut old) = setup();
        s.enable(&c).unwrap();
        let vpn = vpn_default();
        s.network.adapters.push(Adapter {
            id: vpn.interface.clone(),
            name: "Mihomo".into(),
            addresses: vec!["198.18.0.1/30".into()],
            gateway: vpn.gateway.to_string(),
        });
        s.network.rows.push(vpn.clone());
        assert_eq!(current_status(&s), RoutingStatus::Active);

        // 内网默认路由回来了，只允许再次移除原来记录的那一条。
        let active = s.network.rows.clone();
        let internal = old.iter().find(|r| r.interface == c.internal_id).unwrap();
        s.network.rows.push(internal.clone());
        assert_eq!(current_status(&s), RoutingStatus::Changed);
        s.reapply().unwrap();
        assert_eq!(s.network.rows, active);
        assert_eq!(current_status(&s), RoutingStatus::Active);
        s.restore().unwrap();
        old.push(vpn);
        assert_eq!(s.network.rows.len(), old.len());
        assert!(old.iter().all(|r| s.network.rows.contains(r)));
    }

    #[test]
    fn vpn_cannot_replace_the_selected_external_default() {
        let (c, mut s, _) = setup();
        s.enable(&c).unwrap();
        s.network.rows.retain(|r| r.interface != c.external_id);
        s.network.rows.push(vpn_default());
        let before = s.network.rows.clone();
        assert_eq!(current_status(&s), RoutingStatus::Changed);
        assert!(s.reapply().is_err());
        assert_eq!(s.network.rows, before);
    }

    #[test]
    fn unexpected_default_on_a_selected_adapter_still_blocks_reapply() {
        let (c, mut s, _) = setup();
        s.enable(&c).unwrap();
        s.network.rows.push(vpn_default());
        let mut other = s
            .network
            .rows
            .iter()
            .find(|r| r.interface == c.external_id)
            .unwrap()
            .clone();
        other.gateway = "192.168.43.254".parse().unwrap();
        s.network.rows.push(other);
        let before = s.network.rows.clone();
        assert_eq!(current_status(&s), RoutingStatus::Changed);
        assert!(s.reapply().is_err());
        assert_eq!(s.network.rows, before);
    }

    #[test]
    fn conflicting_vpn_route_for_the_internal_network_is_still_rejected() {
        let (c, mut s, _) = setup();
        s.enable(&c).unwrap();
        let mut conflict = vpn_default();
        let internal = s.network.rows.iter().find(|r| r.prefix == 8).unwrap();
        conflict.network = internal.network;
        conflict.prefix = internal.prefix;
        s.network.rows.push(conflict);
        let before = s.network.rows.clone();
        assert_eq!(current_status(&s), RoutingStatus::Changed);
        assert!(s.reapply().is_err());
        assert_eq!(s.network.rows, before);
    }
    /// 验证重开后的状态由实际路由决定。
    ///
    /// # 作者
    /// lhy
    #[test]
    fn reopening_rechecks_real_routes() {
        let (c, mut s, _) = setup();
        s.enable(&c).unwrap();
        let s = Service {
            network: s.network,
            journal: s.journal,
        };
        assert_eq!(
            s.status(None, &s.network.adapters, &s.network.rows)
                .unwrap(),
            RoutingStatus::Active
        );
    }
}
