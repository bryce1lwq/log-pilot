use crate::models::DemoWorkspaceInfo;
use std::fs::{self, File};
use std::io::{BufWriter, Write};
use std::path::Path;

/// Generates a realistic Java demo workspace (Java source + MyBatis XML + schema.sql + multi-MB log file)
/// so judges and users can immediately experience end-to-end big-log parsing & AI diagnosis.
pub fn ensure_demo_workspace(base_dir: &Path) -> Result<DemoWorkspaceInfo, String> {
    let demo_root = base_dir.join("demo-workspace");
    let project_root = demo_root.join("expense-demo-service");
    let java_dir = project_root.join("src/main/java/com/bosssoft/expense/service");
    let mapper_dir = project_root.join("src/main/resources/mapper");
    let ddl_path = demo_root.join("schema.sql");
    let log_path = demo_root.join("production-expense-demo.log");

    fs::create_dir_all(&java_dir).map_err(|e| format!("创建演示源码目录失败: {e}"))?;
    fs::create_dir_all(&mapper_dir).map_err(|e| format!("创建演示 Mapper 目录失败: {e}"))?;

    let java_source = r#"package com.bosssoft.expense.service;

import java.math.BigDecimal;

public class ExpenseAuditService {

    private BudgetMapper budgetMapper;
    private ExpenseBillMapper expenseBillMapper;

    /**
     * 校验部门年度报销预算额度
     */
    public void checkDepartmentBudget(String deptCode, BigDecimal applyAmount) {
        BudgetRecord record = budgetMapper.selectByDeptAndYear(deptCode, 2026);
        // 隐患点：若部门尚未初始化年度预算，record 或 budgetLimit 为 null，直接 compareTo 会触发 NPE
        BigDecimal budgetLimit = record.getBudgetLimit();
        BigDecimal usedAmount = record.getUsedAmount();
        BigDecimal remaining = budgetLimit.subtract(usedAmount);
        if (applyAmount.compareTo(remaining) > 0) {
            throw new IllegalStateException("报销金额超出部门剩余预算额度");
        }
    }

    /**
     * 提交报销单据入库
     */
    public void submitExpenseBill(String billNo, String deptCode, BigDecimal amount) {
        if (billNo == null || billNo.trim().isEmpty()) {
            throw new IllegalArgumentException("单据编号不能为空");
        }
        expenseBillMapper.insertBill(billNo, deptCode, amount);
    }
}
"#;
    fs::write(java_dir.join("ExpenseAuditService.java"), java_source)
        .map_err(|e| format!("写入演示 Java 文件失败: {e}"))?;

    let mapper_xml = r#"<?xml version="1.0" encoding="UTF-8" ?>
<!DOCTYPE mapper PUBLIC "-//mybatis.org//DTD Mapper 3.0//EN" "http://mybatis.org/dtd/mybatis-3-mapper.dtd">
<mapper namespace="com.bosssoft.expense.mapper.BudgetMapper">
    <select id="selectByDeptAndYear" resultType="com.bosssoft.expense.entity.BudgetRecord">
        SELECT id, dept_code, fiscal_year, budget_limit, used_amount, status, updated_at
        FROM t_expense_budget
        WHERE dept_code = #{deptCode}
          AND fiscal_year = #{fiscalYear}
          AND is_deleted = 0
    </select>
</mapper>
"#;
    fs::write(mapper_dir.join("ExpenseAuditMapper.xml"), mapper_xml)
        .map_err(|e| format!("写入演示 Mapper XML 失败: {e}"))?;

    let schema_sql = r#"CREATE TABLE `t_expense_budget` (
  `id` bigint NOT NULL AUTO_INCREMENT COMMENT '主键',
  `dept_code` varchar(64) NOT NULL COMMENT '部门编码',
  `fiscal_year` int NOT NULL COMMENT '预算年度',
  `budget_limit` decimal(18,2) DEFAULT NULL COMMENT '年度预算上限',
  `used_amount` decimal(18,2) DEFAULT '0.00' COMMENT '已使用金额',
  `status` tinyint NOT NULL DEFAULT '1' COMMENT '状态：1启用 0停用',
  `is_deleted` tinyint NOT NULL DEFAULT '0',
  `updated_at` datetime DEFAULT CURRENT_TIMESTAMP,
  PRIMARY KEY (`id`),
  UNIQUE KEY `uk_dept_year` (`dept_code`, `fiscal_year`)
) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4 COMMENT='部门报销预算表';

CREATE TABLE `t_expense_bill` (
  `id` bigint NOT NULL AUTO_INCREMENT,
  `bill_no` varchar(64) NOT NULL COMMENT '报销单号',
  `dept_code` varchar(64) NOT NULL COMMENT '部门编码',
  `applicant_phone` varchar(32) DEFAULT NULL COMMENT '申请人手机',
  `amount` decimal(18,2) NOT NULL COMMENT '报销金额',
  `status` varchar(32) NOT NULL COMMENT '单据状态',
  `created_at` datetime DEFAULT CURRENT_TIMESTAMP,
  PRIMARY KEY (`id`),
  UNIQUE KEY `uk_bill_no` (`bill_no`)
) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4 COMMENT='费用报销单据表';
"#;
    fs::write(&ddl_path, schema_sql).map_err(|e| format!("写入演示 DDL 失败: {e}"))?;

    // Generate a ~8MB realistic Spring Boot log file with 80,000+ lines and clustered exceptions
    if !log_path.exists() {
        let file = File::create(&log_path).map_err(|e| format!("创建演示日志文件失败: {e}"))?;
        let mut writer = BufWriter::with_capacity(256 * 1024, file);

        for i in 0..75_000usize {
            writeln!(
                writer,
                "2026-12-03 14:{:02}:{:02}.{:03} INFO  [http-nio-8080-exec-{}] com.bosssoft.expense.web.AccessFilter - POST /api/expense/query status=200 cost={}ms",
                (i / 3600) % 60,
                (i / 60) % 60,
                i % 1000,
                (i % 16) + 1,
                (i % 45) + 5
            )
            .map_err(|e| e.to_string())?;

            if i % 500 == 120 {
                writeln!(
                    writer,
                    "2026-12-03 14:{:02}:{:02}.214 ERROR [http-nio-8080-exec-5] traceId=TR20261203{:05} com.bosssoft.expense.web.ExpenseController - 报销单提交校验失败 userPhone=13859012345 idCard=350102199205121234 clientIp=10.168.12.45 Authorization: Bearer eyJhbGciOiJIUzI1NiJ9.eyJzdWIiOiJ1c2VyMSJ9.SflKxwRJSMeKKF2QT4fwpMeJf36POk6yJV_adQssw5c\norg.springframework.web.util.NestedServletException: Request processing failed\n\tat org.springframework.web.servlet.FrameworkServlet.processRequest(FrameworkServlet.java:1014)\nCaused by: java.lang.NullPointerException: Cannot invoke \"java.math.BigDecimal.subtract(java.math.BigDecimal)\" because \"budgetLimit\" is null\n\tat com.bosssoft.expense.service.ExpenseAuditService.checkDepartmentBudget(ExpenseAuditService.java:18)\n\tat com.bosssoft.expense.web.ExpenseController.submit(ExpenseController.java:64)\n\tat sun.reflect.NativeMethodAccessorImpl.invoke0(Native Method)",
                    (i / 3600) % 60,
                    (i / 60) % 60,
                    i
                )
                .map_err(|e| e.to_string())?;
            } else if i % 1500 == 300 {
                writeln!(
                    writer,
                    "2026-12-03 14:{:02}:{:02}.511 ERROR [http-nio-8080-exec-9] traceId=TR20261203{:05} com.bosssoft.expense.service.ExpenseAuditService - 写入 t_expense_bill 失败 clientIp=192.168.10.88\norg.springframework.dao.DuplicateKeyException: ### Error updating database. Cause: java.sql.SQLIntegrityConstraintViolationException: Duplicate entry 'BX202612030001' for key 't_expense_bill.uk_bill_no'\nCaused by: java.sql.SQLIntegrityConstraintViolationException: Duplicate entry 'BX202612030001' for key 't_expense_bill.uk_bill_no'\n\tat com.mysql.cj.jdbc.exceptions.SQLError.createSQLException(SQLError.java:117)\n\tat com.bosssoft.expense.service.ExpenseAuditService.submitExpenseBill(ExpenseAuditService.java:31)\n\tat com.bosssoft.expense.web.ExpenseController.submit(ExpenseController.java:71)",
                    (i / 3600) % 60,
                    (i / 60) % 60,
                    i
                )
                .map_err(|e| e.to_string())?;
            } else if i % 2500 == 700 {
                writeln!(
                    writer,
                    "2026-12-03 14:{:02}:{:02}.889 ERROR [http-nio-8080-exec-3] traceId=TR20261203{:05} com.bosssoft.expense.service.ExpenseAuditService - 预算超限拦截\njava.lang.IllegalStateException: 报销金额超出部门剩余预算额度\n\tat com.bosssoft.expense.service.ExpenseAuditService.checkDepartmentBudget(ExpenseAuditService.java:20)\n\tat com.bosssoft.expense.web.ExpenseController.submit(ExpenseController.java:64)",
                    (i / 3600) % 60,
                    (i / 60) % 60,
                    i
                )
                .map_err(|e| e.to_string())?;
            }
        }
        writer.flush().map_err(|e| e.to_string())?;
    }

    Ok(DemoWorkspaceInfo {
        log_file_path: log_path.to_string_lossy().into_owned(),
        project_path: project_root.to_string_lossy().into_owned(),
        ddl_path: ddl_path.to_string_lossy().into_owned(),
        package_prefix: "com.bosssoft".to_string(),
    })
}
