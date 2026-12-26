# src/update/
> L2 | 父级 [命令行与桌面](../AGENTS.md)

- mod.rs 在独立于 MOD 的 CLI 和桌面后台检查中共用官网签名清单，Windows 向系统查询工具路径，一次性确认值绑定程序路径、版本与完整清单。
- install.rs 只处理已确认的官方包，互斥安装、检查摘要并分平台切换，Windows 原生包仅替换程序。失败时保留可恢复的原件。Linux 的提权进程不读取用户目录，从标准输入收到清单和包后重新校验，再交给 apt 安装。
- tests.rs 用测试密钥和临时目录验证签名、版本、确认失效与恢复，不访问用户项目。实际安装测试默认跳过，仅供一次性 Linux 环境运行。

2026-12-26 复用 Studio 的签名检查和确认安装。只接受 oh-my-map 的清单，Mac 解压 oh-my-map.app，Windows 解压 oh-my-map/oh-my-map.exe。
[PROTOCOL]: 变更时更新此头部，然后检查 AGENTS.md
