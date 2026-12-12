# Java 高频笔试题库与参考答案（中高级/6 年经验版）

> 面向社招 Java 工程师笔试，覆盖 5 大高频题型：**Java 基础代码输出陷阱、多线程手写题、SQL 实战题、高频手写算法题、框架与架构简答题**。

---

## 一、Java 基础与代码输出陷阱题（笔试最爱考）

### 1. `Integer` 缓存池与自动拆箱
**题目**：写出以下代码的输出结果。
```java
Integer a = 100, b = 100;
Integer c = 200, d = 200;
int e = 200;
System.out.println(a == b);
System.out.println(c == d);
System.out.println(c == e);
```
**答案**：`true`、`false`、`true`
**解析**：
- `Integer.valueOf()` 默认缓存 `-128 ~ 127` 之间的对象，所以 `a` 和 `b` 指向同一缓存对象（`true`）；
- `200` 超出缓存范围，会 `new Integer(200)`，引用不同（`false`）；
- 包装类 `c` 与基本类型 `e` 用 `==` 比较时会触发**自动拆箱**，比较的是数值（`true`）。

---

### 2. `String` 常量池与编译期优化
**题目**：写出输出结果。
```java
String s1 = "ab";
String s2 = "a" + "b";
String a = "a";
String s3 = a + "b";
final String b = "a";
String s4 = b + "b";
System.out.println(s1 == s2);
System.out.println(s1 == s3);
System.out.println(s1 == s4);
```
**答案**：`true`、`false`、`true`
**解析**：
- `s2` 两个都是字面量，编译期直接折叠为 `"ab"`，指向常量池同一对象；
- `s3` 含普通变量 `a`，运行期通过 `StringBuilder`/动态拼接在堆中生成新对象，地址不同；
- `b` 被 `final` 修饰为编译期常量，`b + "b"` 同样在编译期优化为 `"ab"`。

---

### 3. `try - catch - finally` 执行顺序与返回值
**题目**：`test1()` 和 `test2()` 分别返回什么？
```java
public static int test1() {
    int x = 1;
    try {
        return x;
    } finally {
        x = 2;
    }
}

public static int test2() {
    int x = 1;
    try {
        return x;
    } finally {
        return 2;
    }
}
```
**答案**：`test1()` 返回 **`1`**；`test2()` 返回 **`2`**。
**解析**：
- `test1()` 中执行 `return x` 时，会先把 `x` 的值 `1` 暂存到返回槽，再执行 `finally` 把局部变量 `x` 改为 `2`，最终返回的是暂存的 `1`。（注：如果返回的是**可变对象**并在 `finally` 中修改了对象内部属性，则修改会生效。）
- `test2()` 中 `finally` 里直接写了 `return 2`，会覆盖 `try` 中的返回值（甚至吞掉异常，实际开发严禁在 `finally` 中 `return`）。

---

### 4. 父类与子类初始化执行顺序
**题目**：`new Child()` 的输出顺序是什么？
```java
class Parent {
    static { System.out.print("1 "); }
    { System.out.print("2 "); }
    Parent() { System.out.print("3 "); }
}
class Child extends Parent {
    static { System.out.print("4 "); }
    { System.out.print("5 "); }
    Child() { System.out.print("6 "); }
}
```
**答案**：`1 4 2 3 5 6`
**解析**：**先静态（父 → 子），再实例（父构造块 → 父构造器 → 子构造块 → 子构造器）**。若第二次 `new Child()`，静态块不再执行，只输出 `2 3 5 6`。

---

### 5. `HashMap` 与重写 `equals` / `hashCode` 的坑
**题目**：某自定义类 `User` 只重写了 `equals()` 没重写 `hashCode()`，把 `new User(1, "Tom")` 放进 `HashMap` 当 key，再用另一个 `new User(1, "Tom")` 去 `get()`，能取到吗？
**答案**：**大概率取不到（返回 `null`）**。
**解析**：`HashMap` 先用 `hashCode()` 算桶位置，再在桶内用 `equals()` 对比。未重写 `hashCode()` 默认使用 `Object.hashCode()`（与对象内存地址相关），两个 `new` 出来的对象哈希值不同，直接落到不同桶里，根本不会走到 `equals()`。

---

## 二、多线程与并发手写题

### 1. 手写线程安全的单例模式（双重检查锁 DCL）
```java
public class Singleton {
    // 必须加 volatile：禁止指令重排，防止其他线程拿到未初始化完成的半成品对象
    private static volatile Singleton instance;

    private Singleton() {}

    public static Singleton getInstance() {
        if (instance == null) { // 第一次检查：避免每次获取都加锁
            synchronized (Singleton.class) {
                if (instance == null) { // 第二次检查：防止多线程同时通过第一次检查后重复创建
                    instance = new Singleton();
                }
            }
        }
        return instance;
    }
}
```
**核心考点**：`instance = new Singleton()` 分三步（分配内存 → 初始化对象 → 引用指向内存），不加 `volatile` 可能重排为 `1 → 3 → 2`，导致另一线程判断 `instance != null` 后拿到半初始化对象。

---

### 2. 两个线程交替打印 1 ~ 100（奇偶数交替）
```java
public class AlternatePrint {
    private int num = 1;
    private final Object lock = new Object();

    public void print(boolean isOdd) {
        while (true) {
            synchronized (lock) {
                while (num <= 100 && (num % 2 == 1) != isOdd) {
                    try {
                        lock.wait();
                    } catch (InterruptedException e) {
                        Thread.currentThread().interrupt();
                        return;
                    }
                }
                if (num > 100) {
                    lock.notifyAll();
                    break;
                }
                System.out.println(Thread.currentThread().getName() + ": " + num++);
                lock.notifyAll();
            }
        }
    }

    public static void main(String[] args) {
        AlternatePrint task = new AlternatePrint();
        new Thread(() -> task.print(true), "Odd").start();
        new Thread(() -> task.print(false), "Even").start();
    }
}
```
**核心考点**：等待条件必须用 `while` 而不是 `if`（防止虚假唤醒）。

---

### 3. 为什么 `volatile` 不能保证 `count++` 的线程安全？
**答案**：
- `volatile` 只保证**可见性**和**禁止指令重排（有序性）**，不保证**原子性**。
- `count++` 底层包含 3 步：读取 `count` → 加 1 → 写回主内存。多线程并发时可能读到相同旧值导致更新丢失。
- **解法**：改用 `AtomicInteger`（底层 CAS）或加锁（`synchronized` / `ReentrantLock`）。

---

## 三、SQL 手写必考题（后端笔试几乎必出）

假设有两张表：
- 员工表 `emp(id, name, dept_id, salary)`
- 订单/报销表 `orders(id, emp_id, status, amount, create_time)`

### 1. 分组取 Top N：查每个部门薪资排名前 2 的员工
```sql
SELECT id, name, dept_id, salary
FROM (
    SELECT id, name, dept_id, salary,
           DENSE_RANK() OVER (PARTITION BY dept_id ORDER BY salary DESC) AS rk
    FROM emp
) t
WHERE t.rk <= 2;
```
> 注：并列算同名次用 `DENSE_RANK()`（如 1,1,2）；严格取前两条用 `ROW_NUMBER()`（如 1,2）。

---

### 2. 查重复数据：查出员工表中重名的姓名及出现次数
```sql
SELECT name, COUNT(*) AS cnt
FROM emp
GROUP BY name
HAVING COUNT(*) > 1;
```
> 考点：`WHERE` 在分组前过滤，`HAVING` 在 `GROUP BY` 聚合后过滤。

---

### 3. 条件聚合（行转列）：按员工统计“已通过”和“已驳回”的报销总金额
```sql
SELECT emp_id,
       SUM(CASE WHEN status = 'APPROVED' THEN amount ELSE 0 END) AS approved_amount,
       SUM(CASE WHEN status = 'REJECTED' THEN amount ELSE 0 END) AS rejected_amount
FROM orders
GROUP BY emp_id;
```

---

### 4. 差集查询：查出从未提交过报销单的员工
```sql
SELECT e.id, e.name
FROM emp e
LEFT JOIN orders o ON e.id = o.emp_id
WHERE o.id IS NULL;
```
> 考点：用 `LEFT JOIN ... WHERE 右表主键 IS NULL` 比 `NOT IN` 更安全高效（`NOT IN` 遇到 `NULL` 会返回空集且易走全表扫）。

---

### 5. 慢 SQL 索引失效改写题
**原慢 SQL**（`create_time` 有索引，但查得很慢）：
```sql
SELECT id, amount FROM orders WHERE DATE(create_time) = '2026-01-01';
```
**问题**：对索引列 `create_time` 使用了函数 `DATE()`，导致索引失效走全表扫描。
**改写后**：
```sql
SELECT id, amount
FROM orders
WHERE create_time >= '2026-01-01 00:00:00'
  AND create_time <  '2026-01-02 00:00:00';
```

---

## 四、高频手写算法题（Easy ~ Medium，务必默写熟练）

### 1. 手写 LRU 缓存（社招 Java 笔试第一高频题）
**简洁版（基于 `LinkedHashMap`，面试先问能不能用标准库）**：
```java
import java.util.LinkedHashMap;
import java.util.Map;

public class LRUCache extends LinkedHashMap<Integer, Integer> {
    private final int capacity;

    public LRUCache(int capacity) {
        // accessOrder = true 表示按访问顺序排序（最近访问的放队尾）
        super(capacity, 0.75f, true);
        this.capacity = capacity;
    }

    public int get(int key) {
        return super.getOrDefault(key, -1);
    }

    public void put(int key, int value) {
        super.put(key, value);
    }

    @Override
    protected boolean removeEldestEntry(Map.Entry<Integer, Integer> eldest) {
        return size() > capacity;
    }
}
```
> 若要求不借助 `LinkedHashMap`，核心思路是 **`HashMap<Integer, Node>`（O(1) 查找） + 双向链表（O(1) 移到头部和删尾节点）**。

---

### 2. 反转单链表（LeetCode 206）
```java
public ListNode reverseList(ListNode head) {
    ListNode prev = null;
    ListNode curr = head;
    while (curr != null) {
        ListNode next = curr.next; // 暂存后继
        curr.next = prev;          // 指针反转
        prev = curr;               // prev 前移
        curr = next;               // curr 前移
    }
    return prev;
}
```
**复杂度**：时间 `O(n)`，空间 `O(1)`。

---

### 3. 无重复字符的最长子串（LeetCode 3，滑动窗口）
```java
import java.util.HashMap;
import java.util.Map;

public int lengthOfLongestSubstring(String s) {
    Map<Character, Integer> map = new HashMap<>();
    int maxLen = 0, left = 0;
    for (int right = 0; right < s.length(); right++) {
        char c = s.charAt(right);
        if (map.containsKey(c)) {
            // 注意取 max，防止 left 指针往回跳
            left = Math.max(left, map.get(c) + 1);
        }
        map.put(c, right);
        maxLen = Math.max(maxLen, right - left + 1);
    }
    return maxLen;
}
```

---

### 4. 有效的括号（LeetCode 20，栈）
```java
import java.util.ArrayDeque;
import java.util.Deque;

public boolean isValid(String s) {
    Deque<Character> stack = new ArrayDeque<>();
    for (char c : s.toCharArray()) {
        if (c == '(') stack.push(')');
        else if (c == '[') stack.push(']');
        else if (c == '{') stack.push('}');
        else if (stack.isEmpty() || stack.pop() != c) return false;
    }
    return stack.isEmpty();
}
```

---

### 5. 两数之和（LeetCode 1，哈希表）
```java
import java.util.HashMap;
import java.util.Map;

public int[] twoSum(int[] nums, int target) {
    Map<Integer, Integer> map = new HashMap<>();
    for (int i = 0; i < nums.length; i++) {
        int complement = target - nums[i];
        if (map.containsKey(complement)) {
            return new int[]{map.get(complement), i};
        }
        map.put(nums[i], i);
    }
    return new int[0];
}
```

---

## 五、常见框架与架构简答题（笔试卷最后 2~3 道大题）

### 1. Redis 缓存与 MySQL 数据库双写一致性怎么保证？
**参考要点**：
- **常规首选方案（Cache Aside 旁路缓存）**：**先更新数据库，再删除缓存**（比“更新缓存”更安全，避免并发写乱序和无效计算）。
- **并发兜底**：
  - 给缓存设置合理的 TTL 过期时间做最终一致兜底；
  - 若删缓存失败，通过**重试机制 / 消息队列异步重试**，或基于 **Canal 监听 MySQL binlog** 异步删除缓存，彻底解耦；
  - 强一致极端场景（如余额/库存）可加读写锁或直接走数据库。

---

### 2. Redis 实现分布式锁需要注意哪些核心问题？
**参考要点**：
1. **原子加锁 + 过期时间**：使用 `SET key value NX EX 30`，防止加锁后服务宕机导致死锁；
2. **防误删他人锁**：`value` 存当前线程/请求唯一标识（UUID），解锁时用 **Lua 脚本**原子执行“先比对 value，一致再 `DEL`”；
3. **锁续期（看门狗）**：若业务执行时间超过锁过期时间，使用 **Redisson WatchDog** 定时自动续期，避免锁提前释放引发并发问题。

---

### 3. Spring 事务传播行为 `REQUIRED` 和 `REQUIRES_NEW` 的区别？
**参考要点**：
- **`REQUIRED`（默认）**：如果当前存在事务就加入该事务；没有就新建一个事务。内外层共用同一个事务，任意一方抛异常都会整体回滚。
- **`REQUIRES_NEW`**：无论当前有没有事务，都**挂起当前事务并新建一个完全独立的事务**。典型场景：主业务下单失败回滚，但**操作日志/异常记录**需要用 `REQUIRES_NEW` 独立提交落库，不受主事务回滚影响。

---

## 六、Java 面试最常见基础高频题（一面热身必考）

> 这部分是最经典的基础“八股文”，一面开场经常用来快速摸底，建议熟读成诵、回答时言简意赅。

---

### （一）Java 基础与集合（8 题）

#### 1. `==` 和 `equals()` 的区别？`hashCode()` 和 `equals()` 有什么关系？
- **`==`**：基本类型比较**值**；引用类型比较**内存地址**。
- **`equals()`**：默认等价于 `==`（`Object` 实现），但 `String`、`Integer` 等类重写后比较的是**内容**。
- **两者契约关系**：
  - `equals()` 为 `true` 的两个对象，`hashCode()` **必须相等**；
  - `hashCode()` 相等的两个对象，`equals()` **不一定为 `true`**（哈希冲突）；
  - 重写 `equals()` 时必须同时重写 `hashCode()`，否则放进 `HashMap`/`HashSet` 会出错。

#### 2. `String`、`StringBuilder`、`StringBuffer` 的区别？
- **`String`**：不可变（底层 `final` 修饰数组），每次拼接都会创建新对象，适合少量字符串常量操作。
- **`StringBuilder`**：可变，**线程不安全**，性能最高，适合**单线程**下频繁字符串拼接（最常用）。
- **`StringBuffer`**：可变，方法加了 `synchronized`，**线程安全**，性能略低，适合多线程共享拼接。

#### 3. `ArrayList` 和 `LinkedList` 的区别？`ArrayList` 怎么扩容？
- **底层结构**：`ArrayList` 基于**动态数组**（连续内存）；`LinkedList` 基于**双向链表**。
- **性能对比**：`ArrayList` 随机查询快 `O(1)`，中间增删慢 `O(n)`（需移动元素）；`LinkedList` 头尾增删快 `O(1)`，随机查询慢 `O(n)`（需遍历）。日常 95% 场景优先用 `ArrayList`。
- **`ArrayList` 扩容机制**：无参构造初始为空数组，第一次 `add` 扩容到 **10**；之后每次容量不足时扩容为原来的 **1.5 倍**（`oldCapacity + (oldCapacity >> 1)`），通过 `Arrays.copyOf` 复制到新数组。

#### 4. `HashMap` 底层原理（JDK 1.8）？为什么容量是 2 的幂次方？
- **底层结构**：**数组 + 链表 + 红黑树**。
  - 当链表长度 ≥ **8** 且数组长度 ≥ **64** 时，链表转为红黑树（降低查询复杂度到 `O(log n)`）；数组小于 64 时优先触发扩容而非树化。
  - 红黑树节点数 ≤ **6** 时退化为链表。
- **核心参数**：默认初始容量 **16**，默认负载因子 **0.75**（空间与哈希冲突的折中），超过阈值（`容量 × 0.75`）扩容为原来的 **2 倍**。
- **为什么容量是 2 的幂次方**：
  1. 计算桶下标时可用位运算 `(n - 1) & hash` 替代取模 `hash % n`，效率极高；
  2. 扩容为 2 倍时，元素要么留在原位置，要么移动到 `原位置 + 旧容量`，只需看高位 1 个 bit，无需重新计算哈希。

#### 5. `final`、`finally`、`finalize` 的区别？
- **`final`**：修饰类（不可继承）、方法（不可重写）、变量（基本类型值不可变，引用类型地址不可变）。
- **`finally`**：配合 `try-catch` 使用，无论是否抛异常都会执行（通常用于关闭连接、释放锁）。
- **`finalize`**：`Object` 类的方法，GC 回收对象前的最后一次回调（已废弃，不可靠，不要在业务中使用）。

#### 6. 抽象类（`abstract class`）和接口（`interface`）的区别？
- **继承/实现**：类只能**单继承**一个抽象类，但可以**多实现**多个接口。
- **成员限制**：抽象类可以有构造方法、普通成员变量、任意修饰符方法；接口无构造方法，成员变量默认 `public static final`，方法默认 `public abstract`（JDK 8+ 支持 `default` 默认方法和 `static` 方法）。
- **设计语义**：抽象类表达 **“is-a”**（模板复用），接口表达 **“has-a / can-do”**（行为能力契约）。

#### 7. 深拷贝与浅拷贝的区别？
- **浅拷贝**：只复制对象本身和基本类型字段，引用类型字段只复制**引用地址**（新旧对象共享同一个子对象，改一个会影响另一个，如 `Object.clone()`、`BeanUtils.copyProperties()`）。
- **深拷贝**：连同内部所有引用类型对象一起递归复制一份全新副本，新旧对象完全独立（常见方式：重写 `clone()`、序列化反序列化、JSON 序列化转换）。

#### 8. Java 反射是什么？优缺点和常见场景？
- **定义**：在**运行期**动态获取类的信息（属性、方法、注解）并动态创建对象、调用方法的能力。
- **优点**：极高灵活性与扩展性；**缺点**：跳过编译期检查、有性能开销、破坏封装性。
- **常见场景**：Spring IoC 实例化 Bean、AOP 动态代理、JDBC 加载驱动、MyBatis ORM 结果集映射、自定义注解解析。

---

### （二）JVM 基础（4 题）

#### 1. JVM 运行时数据区分为哪几部分？哪些线程私有、哪些共享？
- **线程私有**：
  - **程序计数器**：记录当前线程执行的字节码行号（唯一不会 OOM 的区域）；
  - **虚拟机栈**：存放方法调用的栈帧（局部变量表、操作数栈等），过深会 `StackOverflowError`；
  - **本地方法栈**：为 Native 方法服务。
- **线程共享**：
  - **堆（Heap）**：存放几乎所有对象实例与数组，GC 的主战场（分新生代 Eden/S0/S1 与老年代）；
  - **方法区（JDK 8 为元空间 Metaspace）**：存放类元信息、常量、静态变量等（元空间使用本地直接内存）。

#### 2. JVM 如何判断对象已死？常见垃圾回收算法有哪些？
- **存活判定**：主流使用**可达性分析算法**（从 `GC Roots` 出发向下搜索，不可达对象即为可回收；`GC Roots` 包括虚拟机栈局部变量、静态属性、常量、本地方法栈引用等），而非引用计数法（解决不了循环引用）。
- **常见 GC 算法**：
  - **标记-清除**：产生大量内存碎片；
  - **标记-复制**：无碎片但浪费一半空间，适合**新生代**（朝生夕死对象多）；
  - **标记-整理**：无碎片、不浪费空间但移动对象成本高，适合**老年代**；
  - **分代收集**：新生代用复制算法，老年代用标记-清除或标记-整理（现代常用 G1 收集器，按 Region 划分并支持设置最大停顿时间）。

#### 3. 什么是双亲委派模型？有什么作用？
- **流程**：类加载器收到加载请求时，不会自己先加载，而是先向上委派给父类加载器（`AppClassLoader` → `Ext/PlatformClassLoader` → `BootstrapClassLoader`），只有父类加载不了时，子类才尝试自己加载。
- **作用**：
  1. **防止核心类被篡改**（比如你自己写个 `java.lang.String` 永远不会被加载）；
  2. **避免类重复加载**，保证全局唯一性。

#### 4. 常见 OOM 异常有哪些？
- `java.lang.OutOfMemoryError: Java heap space`：堆内存溢出（大对象、内存泄漏、导出全量加载）；
- `java.lang.OutOfMemoryError: Metaspace`：元空间溢出（动态代理生成过多类）；
- `java.lang.OutOfMemoryError: GC overhead limit exceeded`：98% 以上时间在做 GC 但回收不到 2% 内存；
- `java.lang.StackOverflowError`：栈溢出（常见于无限递归调用）。

---

### （三）MySQL 基础（4 题）

#### 1. 事务的 ACID 特性与 4 种隔离级别？MySQL 默认级别怎么解决幻读？
- **ACID**：原子性（Atomicity，靠 `undo log`）、一致性（Consistency）、隔离性（Isolation，靠锁 + MVCC）、持久性（Durability，靠 `redo log`）。
- **4 种隔离级别**：
  1. 读未提交（RU）：可能脏读、不可重复读、幻读；
  2. 读已提交（RC）：解决脏读；
  3. **可重复读（RR，MySQL InnoDB 默认）**：解决脏读、不可重复读，并很大程度解决幻读；
  4. 串行化（Serializable）：全部解决，并发极低。
- **RR 下如何解决幻读**：
  - **快照读**（普通 `SELECT`）：靠 **MVCC（ReadView + undo log 版本链）** 读历史快照；
  - **当前读**（`SELECT ... FOR UPDATE` / `UPDATE` / `DELETE`）：靠 **Next-Key Lock（行锁 + 间隙锁 Gap Lock）** 锁住记录与间隙，防止其他事务在范围内插入新行。

#### 2. InnoDB 和 MyISAM 的核心区别？
| 维度 | InnoDB（默认推荐） | MyISAM |
| --- | --- | --- |
| 事务支持 | 支持 ACID 事务 | 不支持 |
| 锁粒度 | 支持**行级锁**（高并发优） | 只支持**表级锁** |
| 外键 | 支持 | 不支持 |
| 崩溃恢复 | 支持（靠 `redo log`） | 不支持 |
| 索引结构 | 聚簇索引（叶子存整行数据） | 非聚簇索引（叶子存数据地址） |

#### 3. 为什么 MySQL 索引使用 B+ 树，而不用 B 树或哈希表？
- **相比哈希表**：哈希表只支持等值查询，**不支持范围查询（`>` / `BETWEEN`）和排序（`ORDER BY`）**，也不支持最左前缀匹配。
- **相比 B 树**：
  1. B+ 树**非叶子节点只存索引键不存数据**，单页能存更多键，树更矮胖（千万级数据一般只需 3~4 层，减少磁盘 IO）；
  2. B+ 树**叶子节点用双向链表串联**，范围查询和扫表效率极高；
  3. 所有查询都要落到叶子节点，查询性能更稳定。

#### 4. `CHAR` 与 `VARCHAR`、`DELETE` / `TRUNCATE` / `DROP` 的区别？
- **`CHAR(n)` vs `VARCHAR(n)`**：`CHAR` 定长（不足补空格，适合 MD5、状态码、手机号等定长字段）；`VARCHAR` 变长（按实际长度 + 1~2 字节长度前缀存储，省空间）。
- **`DELETE` vs `TRUNCATE` vs `DROP`**：
  - `DELETE`（DML）：逐行删除，可带 `WHERE`，记录 `undo log` **可回滚**，不重置自增 ID；
  - `TRUNCATE`（DDL）：清空整表数据、保留表结构，**不可回滚**，重置自增 ID，速度快；
  - `DROP`（DDL）：连表结构和数据一起彻底删除，不可回滚。

---

### （四）Redis 基础（4 题）

#### 1. Redis 为什么这么快？
1. **纯内存操作**：读写都在内存中完成，无磁盘 IO 瓶颈；
2. **单线程模型（核心网络/命令执行）**：避免了多线程上下文切换和锁竞争开销；
3. **IO 多路复用（epoll）**：单线程高效处理大量并发客户端连接；
4. **底层高效数据结构**：如 SDS（动态字符串）、压缩列表/listpack、跳表（SkipList）等。

#### 2. Redis 5 种常用数据结构及业务场景？
- **String**：缓存对象 JSON、分布式锁（`SET NX EX`）、计数器/限流（`INCR`）。
- **Hash**：存对象部分字段（如用户信息、购物车），可单独修改某个字段。
- **List**：简单消息队列、最新列表/时间线（`LPUSH` + `LRANGE`）。
- **Set**：去重、共同好友/标签交并差集、抽奖（`SRANDMEMBER`）。
- **ZSet（Sorted Set）**：排行榜（按分数排序）、延迟队列（按时间戳做 score）。

#### 3. Redis 持久化：RDB 和 AOF 的区别？
- **RDB（快照）**：定时把内存数据以二进制快照存盘。优点是**文件小、恢复快**；缺点是**可能丢失最后一次快照后的数据**。
- **AOF（追加日志）**：记录每条写命令（支持 `always` / `everysec` / `no` 刷盘策略）。优点是**数据安全性高**（默认每秒刷盘最多丢 1 秒）；缺点是**文件大、恢复慢**。
- **生产最佳实践**：开启 **RDB + AOF 混合持久化**（Redis 4.0+），AOF 重写时前半段存 RDB 快照、后半段存增量 AOF 命令，兼顾恢复速度与数据安全。

#### 4. 缓存穿透、缓存击穿、缓存雪崩怎么解决？
- **缓存穿透**（查数据库里根本不存在的数据，绕过缓存直击 DB）：
  - 解法：① **缓存空对象**（短 TTL）；② **布隆过滤器（Bloom Filter）** 提前拦截不存在的 key；③ 接口层参数合法性校验。
- **缓存击穿**（某个**热点 key** 突然过期，瞬间大量请求同时打到 DB）：
  - 解法：① **互斥锁（分布式锁）** 只放一个线程查 DB 重建缓存；② 热点数据设置**逻辑过期**，后台异步续期。
- **缓存雪崩**（**大量 key 同时过期**或 Redis 宕机，请求全部打垮 DB）：
  - 解法：① 过期时间加**随机抖动值**错峰失效；② Redis 搭建**主从 + 哨兵 / Cluster 集群**高可用；③ 业务层做好**限流、降级与多级缓存**（本地 Caffeine + Redis）。

---

### （五）网络、鉴权与 Spring Boot 基础（4 题）

#### 1. 常见 HTTP 状态码？GET 和 POST 的区别？
- **常见状态码**：`200` 成功、`301` 永久重定向、`302` 临时重定向、`400` 请求参数错误、`401` 未认证/未登录、`403` 无权限、`404` 资源不存在、`500` 服务器内部错误、`502` 网关错误、`503` 服务不可用、`504` 网关超时。
- **GET vs POST**：
  - 语义上 GET 用于查询（幂等）、POST 用于提交/修改；
  - GET 参数拼在 URL 上（有长度限制、会留历史记录），POST 参数放在 Request Body 中（更安全、支持大体积与文件上传）。

#### 2. TCP 三次握手与四次挥手（精简必背）？
- **三次握手（建连）**：客户端发 `SYN` → 服务端回 `SYN + ACK` → 客户端回 `ACK`。
  - *为什么不是两次？* 确认双方的**发送和接收能力**都正常，并防止已失效的旧连接请求突然到达服务端导致资源浪费。
- **四次挥手（断连）**：客户端发 `FIN` → 服务端回 `ACK`（此时服务端可能还有数据没发完）→ 服务端发完数据后发 `FIN` → 客户端回 `ACK` 并等待 `2MSL` 后关闭。
  - *为什么比握手多一次？* TCP 是全双工的，服务端收到 `FIN` 后只能先回 `ACK`，等自己剩余数据发完后才能再发 `FIN`。

#### 3. Cookie、Session、Token（JWT）的区别？
- **Cookie**：存在**客户端浏览器**的小段文本，每次请求自动携带，易篡改且有 4KB 限制。
- **Session**：存在**服务端**（内存或 Redis），客户端仅在 Cookie 里存 `JSESSIONID`；分布式微服务下需要共享 Session（如存 Redis）。
- **Token（JWT）**：**无状态**自包含令牌（Header + Payload + Signature），服务端只需校验签名即可确认身份，天然适合**微服务、跨域与移动端**；缺点是签发后在过期前难以主动提前作废（通常配合 Redis 黑名单或短有效期 + Refresh Token 解决）。

#### 4. Spring Boot 自动装配原理是什么？
1. 启动类标注 `@SpringBootApplication`，它是一个组合注解，核心包含 **`@EnableAutoConfiguration`**。
2. `@EnableAutoConfiguration` 通过 `@Import(AutoConfigurationImportSelector.class)` 扫描所有 jar 包中 `META-INF/spring/org.springframework.boot.autoconfigure.AutoConfiguration.imports`（Spring Boot 2.7 之前是 `META-INF/spring.factories`）里的自动配置类全限定名。
3. 加载时并非全部生效，而是通过 **`@ConditionalOnClass`、`@ConditionalOnMissingBean`、`@ConditionalOnProperty`** 等条件注解，按需装配当前项目实际引入的依赖和配置。
