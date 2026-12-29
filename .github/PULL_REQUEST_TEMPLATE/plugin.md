## 插件投稿

- 插件 ID 和版本
- 新增或更新的功能
- 项目源码、许可证和维护者身份验证方式
- 申请的权限、用途及本次权限变化
- 测试步骤、预期结果、已验证的平台

## 投稿检查

- [ ] 仅修改 `marketplace/plugins/<id>/`，没有提交审批记录和二进制安装包。
- [ ] 已运行 `python3 -B packaging/marketplace check`，更新时提升了版本。
- [ ] 已检查依赖、授权和数据处理，不包含密钥、账号或个人资料。
- [ ] 已在 RTools 手动验证功能。WASM 请提供可复现的构建说明和源码链接。

合并后等待维护者核对精确提交并批准，上架结果见 [审核说明](https://github.com/xiaoye6688/RTools/blob/main/docs/marketplace-review.md)。
